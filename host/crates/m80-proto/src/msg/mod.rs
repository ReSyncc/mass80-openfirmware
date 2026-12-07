//! The typed-payload machinery shared by every channel module in [`crate::chan`].
//!
//! Every payload type implements [`Message`] (CBOR ⇄ struct). Request types additionally implement
//! [`Request`], which ties them to their channel, method id and response type so the link layer can
//! offer a typed `call(req) -> Result<Req::Response>`.
//!
//! Decoding follows the spec's forward-compatibility rule: unknown map keys are ignored. A `null`
//! value for an optional key is treated as absent. An empty payload decodes as an empty map.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::cbor::{CborError, Value};

/// Conversion between a payload type and its CBOR form.
pub trait Message: Sized {
    /// Builds the CBOR value for this payload.
    fn to_value(&self) -> Value;
    /// Parses a payload from a decoded CBOR value.
    fn from_value(v: &Value) -> Result<Self, PayloadError>;

    /// Canonical CBOR bytes for this payload (empty for "no payload" types).
    fn encode(&self) -> Vec<u8> {
        self.to_value().to_canonical()
    }

    /// Parses payload bytes. An empty payload is treated as an empty map.
    fn decode(bytes: &[u8]) -> Result<Self, PayloadError> {
        if bytes.is_empty() {
            return Self::from_value(&Value::Map(Vec::new()));
        }
        Self::from_value(&Value::decode(bytes)?)
    }
}

/// A request payload: knows its channel, method and response type.
pub trait Request: Message {
    /// Channel id the request is sent on.
    const CHAN: u8;
    /// Method id.
    const METHOD: u16;
    /// Payload type of the RSP.
    type Response: Message;
}

/// Payload decoding failure. Maps to device error code 2 ("bad payload").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PayloadError {
    /// Malformed CBOR.
    Cbor(CborError),
    /// Expected a map at the top level.
    NotAMap,
    /// A required key is missing.
    Missing(&'static str),
    /// A key has the wrong type or is out of range.
    Type {
        /// Offending key.
        key: &'static str,
        /// What was expected.
        expected: &'static str,
    },
    /// A key has a value that violates a protocol constraint.
    Invalid {
        /// Offending key.
        key: &'static str,
        /// Constraint description.
        reason: &'static str,
    },
}

impl fmt::Display for PayloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PayloadError::Cbor(e) => write!(f, "{e}"),
            PayloadError::NotAMap => f.write_str("payload is not a map"),
            PayloadError::Missing(k) => write!(f, "missing key {k:?}"),
            PayloadError::Type { key, expected } => write!(f, "key {key:?}: expected {expected}"),
            PayloadError::Invalid { key, reason } => write!(f, "key {key:?}: {reason}"),
        }
    }
}

impl core::error::Error for PayloadError {}

impl From<CborError> for PayloadError {
    fn from(e: CborError) -> Self {
        PayloadError::Cbor(e)
    }
}

/// A field inside a payload map.
pub trait Field: Sized {
    /// CBOR value for the field; `None` omits the key.
    fn to_field(&self) -> Option<Value>;
    /// Parses the value found under `key` (`None` when absent).
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError>;
}

macro_rules! uint_field {
    ($($t:ty),*) => {$(
        impl Field for $t {
            fn to_field(&self) -> Option<Value> {
                Some(Value::Integer(*self as i128))
            }
            fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
                match v {
                    None => Err(PayloadError::Missing(key)),
                    Some(Value::Integer(i)) => <$t>::try_from(*i)
                        .map_err(|_| PayloadError::Type { key, expected: concat!(stringify!($t), " in range") }),
                    Some(_) => Err(PayloadError::Type { key, expected: "integer" }),
                }
            }
        }
    )*};
}
uint_field!(u8, u16, u32, u64, i32, i64);

impl Field for bool {
    fn to_field(&self) -> Option<Value> {
        Some(Value::Bool(*self))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "bool",
            }),
        }
    }
}

impl Field for String {
    fn to_field(&self) -> Option<Value> {
        Some(Value::Text(self.clone()))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Text(s)) => Ok(s.clone()),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "text",
            }),
        }
    }
}

/// A CBOR byte string (distinguishes bytes from arrays of integers).
#[derive(Clone, PartialEq, Eq, Default, Hash)]
pub struct Bytes(pub Vec<u8>);

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.len() <= 32 {
            write!(f, "h'{}'", crate::to_hex(&self.0))
        } else {
            write!(f, "<{} bytes>", self.0.len())
        }
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(v: Vec<u8>) -> Self {
        Bytes(v)
    }
}

impl From<&[u8]> for Bytes {
    fn from(v: &[u8]) -> Self {
        Bytes(v.to_vec())
    }
}

impl core::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl Field for Bytes {
    fn to_field(&self) -> Option<Value> {
        Some(Value::Bytes(self.0.clone()))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Bytes(b)) => Ok(Bytes(b.clone())),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "bytes",
            }),
        }
    }
}

impl Field for [u8; 32] {
    fn to_field(&self) -> Option<Value> {
        Some(Value::Bytes(self.to_vec()))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Bytes(b)) => {
                <[u8; 32]>::try_from(b.as_slice()).map_err(|_| PayloadError::Invalid {
                    key,
                    reason: "must be 32 bytes",
                })
            }
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "bytes",
            }),
        }
    }
}

impl Field for Value {
    fn to_field(&self) -> Option<Value> {
        Some(self.clone())
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        v.cloned().ok_or(PayloadError::Missing(key))
    }
}

impl<T: Field> Field for Option<T> {
    fn to_field(&self) -> Option<Value> {
        self.as_ref().and_then(Field::to_field)
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None | Some(Value::Null) => Ok(None),
            Some(v) => T::from_field(Some(v), key).map(Some),
        }
    }
}

impl<T: Field> Field for Vec<T> {
    fn to_field(&self) -> Option<Value> {
        Some(Value::Array(
            self.iter().filter_map(Field::to_field).collect(),
        ))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| T::from_field(Some(item), key))
                .collect(),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "array",
            }),
        }
    }
}

/// Defines a struct whose CBOR form is a map keyed by the field names.
macro_rules! cbor_map {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $( $(#[$fmeta:meta])* pub $field:ident : $ty:ty ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub struct $name {
            $( $(#[$fmeta])* pub $field: $ty, )*
        }

        impl $crate::msg::Message for $name {
            fn to_value(&self) -> $crate::cbor::Value {
                #[allow(unused_mut)]
                let mut entries = alloc::vec::Vec::new();
                $(
                    if let Some(v) = $crate::msg::Field::to_field(&self.$field) {
                        entries.push((
                            $crate::cbor::Value::Text(alloc::string::String::from(stringify!($field))),
                            v,
                        ));
                    }
                )*
                $crate::cbor::Value::Map(entries)
            }

            fn from_value(v: &$crate::cbor::Value) -> Result<Self, $crate::msg::PayloadError> {
                if v.as_map().is_none() {
                    return Err($crate::msg::PayloadError::NotAMap);
                }
                Ok(Self {
                    $( $field: $crate::msg::Field::from_field(v.get(stringify!($field)), stringify!($field))?, )*
                })
            }
        }

        impl $crate::msg::Field for $name {
            fn to_field(&self) -> Option<$crate::cbor::Value> {
                Some($crate::msg::Message::to_value(self))
            }
            fn from_field(
                v: Option<&$crate::cbor::Value>,
                key: &'static str,
            ) -> Result<Self, $crate::msg::PayloadError> {
                match v {
                    None => Err($crate::msg::PayloadError::Missing(key)),
                    Some(v) => <Self as $crate::msg::Message>::from_value(v),
                }
            }
        }
    };
}
pub(crate) use cbor_map;

/// Defines a request type that carries no payload (spec "—"); encodes to zero bytes and accepts any
/// payload when decoding.
macro_rules! no_payload {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub struct $name;

        impl $crate::msg::Message for $name {
            fn to_value(&self) -> $crate::cbor::Value {
                $crate::cbor::Value::Map(alloc::vec::Vec::new())
            }
            fn from_value(_: &$crate::cbor::Value) -> Result<Self, $crate::msg::PayloadError> {
                Ok($name)
            }
            fn encode(&self) -> alloc::vec::Vec<u8> {
                alloc::vec::Vec::new()
            }
            fn decode(_: &[u8]) -> Result<Self, $crate::msg::PayloadError> {
                Ok($name)
            }
        }
    };
}
pub(crate) use no_payload;

/// Ties a request type to its channel, method and response type.
macro_rules! request {
    ($req:ty, $chan:expr, $method:expr, $rsp:ty) => {
        impl $crate::msg::Request for $req {
            const CHAN: u8 = $chan;
            const METHOD: u16 = $method;
            type Response = $rsp;
        }
    };
}
pub(crate) use request;

cbor_map! {
    /// The empty map `{}` returned by methods that have nothing to report.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct Ack {}
}

/// Device/host error codes carried in ERR frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// 1 — unknown method.
    UnknownMethod,
    /// 2 — bad payload.
    BadPayload,
    /// 3 — busy.
    Busy,
    /// 4 — not found.
    NotFound,
    /// 5 — denied.
    Denied,
    /// 6 — no space.
    NoSpace,
    /// 7 — internal error.
    Internal,
    /// 8 — unsupported.
    Unsupported,
    /// A code this implementation does not know (forward compatibility).
    Other(u32),
}

impl ErrorCode {
    /// Numeric wire value.
    pub const fn code(self) -> u32 {
        match self {
            ErrorCode::UnknownMethod => 1,
            ErrorCode::BadPayload => 2,
            ErrorCode::Busy => 3,
            ErrorCode::NotFound => 4,
            ErrorCode::Denied => 5,
            ErrorCode::NoSpace => 6,
            ErrorCode::Internal => 7,
            ErrorCode::Unsupported => 8,
            ErrorCode::Other(n) => n,
        }
    }

    /// Parses a numeric wire value.
    pub const fn from_code(n: u32) -> ErrorCode {
        match n {
            1 => ErrorCode::UnknownMethod,
            2 => ErrorCode::BadPayload,
            3 => ErrorCode::Busy,
            4 => ErrorCode::NotFound,
            5 => ErrorCode::Denied,
            6 => ErrorCode::NoSpace,
            7 => ErrorCode::Internal,
            8 => ErrorCode::Unsupported,
            n => ErrorCode::Other(n),
        }
    }

    /// Short human-readable name.
    pub const fn name(self) -> &'static str {
        match self {
            ErrorCode::UnknownMethod => "unknown method",
            ErrorCode::BadPayload => "bad payload",
            ErrorCode::Busy => "busy",
            ErrorCode::NotFound => "not found",
            ErrorCode::Denied => "denied",
            ErrorCode::NoSpace => "no space",
            ErrorCode::Internal => "internal",
            ErrorCode::Unsupported => "unsupported",
            ErrorCode::Other(_) => "unknown error",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name(), self.code())
    }
}

/// ERR frame payload: `{"code": uint, "msg": text}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrPayload {
    /// Error code.
    pub code: ErrorCode,
    /// Human-readable message (may be empty).
    pub msg: String,
}

impl ErrPayload {
    /// Builds an ERR payload.
    pub fn new(code: ErrorCode, msg: impl Into<String>) -> Self {
        ErrPayload {
            code,
            msg: msg.into(),
        }
    }
}

impl Message for ErrPayload {
    fn to_value(&self) -> Value {
        Value::Map(alloc::vec![
            (Value::text("code"), Value::from(self.code.code())),
            (Value::text("msg"), Value::Text(self.msg.clone())),
        ])
    }

    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        if v.as_map().is_none() {
            return Err(PayloadError::NotAMap);
        }
        let code = u32::from_field(v.get("code"), "code")?;
        // Be lenient about a missing message: the code alone is meaningful.
        let msg = Option::<String>::from_field(v.get("msg"), "msg")?.unwrap_or_default();
        Ok(ErrPayload {
            code: ErrorCode::from_code(code),
            msg,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    cbor_map! {
        #[derive(Debug, PartialEq)]
        pub struct Sample {
            pub a: u32,
            pub opt: Option<String>,
            pub list: Vec<u16>,
            pub blob: Bytes,
        }
    }

    #[test]
    fn struct_round_trip_and_unknown_keys() {
        let s = Sample {
            a: 5,
            opt: None,
            list: vec![1, 2],
            blob: Bytes(vec![9]),
        };
        let bytes = s.encode();
        assert_eq!(Sample::decode(&bytes).unwrap(), s);

        let mut v = s.to_value();
        if let Value::Map(m) = &mut v {
            m.push((Value::text("future_key"), Value::Array(vec![Value::Null])));
            m.push((Value::from(99u64), Value::from(1u64)));
        }
        assert_eq!(Sample::decode(&v.to_canonical()).unwrap(), s);
    }

    #[test]
    fn null_optional_is_absent_and_errors_are_specific() {
        let v = Value::Map(vec![
            (Value::text("a"), Value::from(1u64)),
            (Value::text("opt"), Value::Null),
            (Value::text("list"), Value::Array(vec![])),
            (Value::text("blob"), Value::Bytes(vec![])),
        ]);
        assert_eq!(Sample::from_value(&v).unwrap().opt, None);

        let missing = Value::Map(vec![(Value::text("a"), Value::from(1u64))]);
        assert_eq!(
            Sample::from_value(&missing),
            Err(PayloadError::Missing("list"))
        );
        let bad = Value::Map(vec![(Value::text("a"), Value::from(-1i64))]);
        assert!(matches!(
            Sample::from_value(&bad),
            Err(PayloadError::Type { key: "a", .. })
        ));
        assert_eq!(Sample::from_value(&Value::Null), Err(PayloadError::NotAMap));
    }

    #[test]
    fn ack_encodes_as_empty_map_and_accepts_empty_payload() {
        assert_eq!(Ack {}.encode(), vec![0xa0]);
        assert_eq!(Ack::decode(&[]).unwrap(), Ack {});
        assert_eq!(Ack::decode(&[0xa1, 0x61, 0x78, 0x01]).unwrap(), Ack {});
    }

    #[test]
    fn error_codes() {
        for n in 1..=8 {
            assert_eq!(ErrorCode::from_code(n).code(), n);
        }
        assert_eq!(ErrorCode::from_code(42), ErrorCode::Other(42));
        let e = ErrPayload::decode(&[0xa1, 0x64, b'c', b'o', b'd', b'e', 0x04]).unwrap();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert_eq!(e.msg, "");
    }
}
