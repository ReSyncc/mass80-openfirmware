//! A small CBOR data model with canonical encoding.
//!
//! Encoding follows RFC 8949 §4.2.1 "core deterministic encoding", which is what `cbor2.dumps(...,
//! canonical=True)` in the Python reference produces for the item types the protocol uses:
//!
//! * integers and lengths in their shortest form,
//! * definite lengths only,
//! * map keys sorted by the bytewise lexicographic order of their *encoded* form,
//! * floats in the shortest of f16/f32/f64 that represents the value exactly (NaN as `f97e00`).
//!
//! Decoding is lenient (accepts non-canonical input, indefinite lengths) but bounded: nesting depth
//! is limited and no allocation is sized from untrusted length headers.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use minicbor::data::{Tag, Type};
use minicbor::{Decoder, Encoder};

/// Maximum nesting depth accepted by the decoder.
pub const MAX_DEPTH: usize = 32;

/// A CBOR data item.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Integer in the CBOR range `-2^64 ..= 2^64-1`.
    Integer(i128),
    /// Byte string.
    Bytes(Vec<u8>),
    /// UTF-8 text string.
    Text(String),
    /// Array.
    Array(Vec<Value>),
    /// Map, in the order the entries were decoded or inserted (encoding sorts them).
    Map(Vec<(Value, Value)>),
    /// Tagged item.
    Tag(u64, Box<Value>),
    /// `true` / `false`.
    Bool(bool),
    /// `null`.
    Null,
    /// `undefined`.
    Undefined,
    /// Other simple value.
    Simple(u8),
    /// Floating point number.
    Float(f64),
}

/// Smallest and largest integer CBOR can represent.
pub const INT_MIN: i128 = -(1i128 << 64);
/// See [`INT_MIN`].
pub const INT_MAX: i128 = (1i128 << 64) - 1;

/// CBOR decoding failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CborError(pub String);

impl fmt::Display for CborError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cbor: {}", self.0)
    }
}

impl core::error::Error for CborError {}

impl From<minicbor::decode::Error> for CborError {
    fn from(e: minicbor::decode::Error) -> Self {
        use alloc::string::ToString;
        CborError(e.to_string())
    }
}

fn err(msg: &str) -> CborError {
    CborError(String::from(msg))
}

impl Value {
    /// Convenience constructor for text.
    pub fn text(s: impl Into<String>) -> Value {
        Value::Text(s.into())
    }

    /// Returns the integer if this is an `Integer`.
    pub fn as_integer(&self) -> Option<i128> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// Returns the text if this is `Text`.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    /// Returns the bytes if this is `Bytes`.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// Returns the entries if this is a `Map`.
    pub fn as_map(&self) -> Option<&[(Value, Value)]> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    /// Returns the items if this is an `Array`.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    /// Looks up a text key in a map (first match).
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_map()?
            .iter()
            .find(|(k, _)| k.as_text() == Some(key))
            .map(|(_, v)| v)
    }

    /// Canonical encoding of this item.
    pub fn to_canonical(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    /// Appends the canonical encoding of this item to `out`.
    pub fn encode_into(&self, out: &mut Vec<u8>) {
        let mut e = Encoder::new(out);
        // Writing into a Vec is infallible.
        let _ = encode_value(&mut e, self);
    }

    /// Decodes one item from the start of `bytes`. Trailing bytes are ignored (as `cbor2.loads`
    /// does).
    pub fn decode(bytes: &[u8]) -> Result<Value, CborError> {
        let mut d = Decoder::new(bytes);
        decode_value(&mut d, 0)
    }

    /// Decodes one item and requires that it spans all of `bytes`.
    pub fn decode_exact(bytes: &[u8]) -> Result<Value, CborError> {
        let mut d = Decoder::new(bytes);
        let v = decode_value(&mut d, 0)?;
        if d.position() != bytes.len() {
            return Err(err("trailing bytes"));
        }
        Ok(v)
    }
}

impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::Integer(v as i128)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Integer(v as i128)
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Value::Integer(v as i128)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Integer(v as i128)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(String::from(v))
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Text(v)
    }
}
impl From<Vec<u8>> for Value {
    fn from(v: Vec<u8>) -> Self {
        Value::Bytes(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}

type EncResult = Result<(), minicbor::encode::Error<core::convert::Infallible>>;

fn encode_value(e: &mut Encoder<&mut Vec<u8>>, v: &Value) -> EncResult {
    match v {
        Value::Integer(i) => {
            let i = (*i).clamp(INT_MIN, INT_MAX);
            if i >= 0 {
                e.u64(i as u64)?;
            } else {
                e.int(
                    minicbor::data::Int::try_from(i).unwrap_or(minicbor::data::Int::from(-1i64)),
                )?;
            }
        }
        Value::Bytes(b) => {
            e.bytes(b)?;
        }
        Value::Text(s) => {
            e.str(s)?;
        }
        Value::Array(a) => {
            e.array(a.len() as u64)?;
            for item in a {
                encode_value(e, item)?;
            }
        }
        Value::Map(m) => {
            let mut entries: Vec<(Vec<u8>, &Value)> =
                m.iter().map(|(k, v)| (k.to_canonical(), v)).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            e.map(entries.len() as u64)?;
            for (k, v) in entries {
                e.writer_mut().extend_from_slice(&k);
                encode_value(e, v)?;
            }
        }
        Value::Tag(t, inner) => {
            e.tag(Tag::new(*t))?;
            encode_value(e, inner)?;
        }
        Value::Bool(b) => {
            e.bool(*b)?;
        }
        Value::Null => {
            e.null()?;
        }
        Value::Undefined => {
            e.undefined()?;
        }
        Value::Simple(s) => {
            e.simple(*s)?;
        }
        Value::Float(f) => encode_float(e, *f)?,
    }
    Ok(())
}

fn encode_float(e: &mut Encoder<&mut Vec<u8>>, f: f64) -> EncResult {
    if f.is_nan() {
        e.writer_mut().extend_from_slice(&[0xf9, 0x7e, 0x00]);
        return Ok(());
    }
    let h = half::f16::from_f64(f);
    if h.to_f64() == f {
        let bits = h.to_bits().to_be_bytes();
        e.writer_mut().extend_from_slice(&[0xf9, bits[0], bits[1]]);
        return Ok(());
    }
    let s = f as f32;
    if s as f64 == f {
        e.f32(s)?;
    } else {
        e.f64(f)?;
    }
    Ok(())
}

fn decode_value(d: &mut Decoder<'_>, depth: usize) -> Result<Value, CborError> {
    if depth > MAX_DEPTH {
        return Err(err("nesting too deep"));
    }
    let remaining = d.input().len().saturating_sub(d.position());
    Ok(match d.datatype()? {
        Type::Bool => Value::Bool(d.bool()?),
        Type::Null => {
            d.null()?;
            Value::Null
        }
        Type::Undefined => {
            d.undefined()?;
            Value::Undefined
        }
        Type::U8 | Type::U16 | Type::U32 | Type::U64 => Value::Integer(d.u64()? as i128),
        Type::I8 | Type::I16 | Type::I32 | Type::I64 | Type::Int => {
            Value::Integer(i128::from(d.int()?))
        }
        Type::F16 => Value::Float(d.f16()? as f64),
        Type::F32 => Value::Float(d.f32()? as f64),
        Type::F64 => Value::Float(d.f64()?),
        Type::Simple => Value::Simple(d.simple()?),
        Type::Bytes => Value::Bytes(d.bytes()?.to_vec()),
        Type::BytesIndef => {
            let mut out = Vec::new();
            for chunk in d.bytes_iter()? {
                out.extend_from_slice(chunk?);
            }
            Value::Bytes(out)
        }
        Type::String => Value::Text(String::from(d.str()?)),
        Type::StringIndef => {
            let mut out = String::new();
            for chunk in d.str_iter()? {
                out.push_str(chunk?);
            }
            Value::Text(out)
        }
        Type::Array | Type::ArrayIndef => {
            let len = d.array()?;
            let mut items = Vec::with_capacity(len.unwrap_or(0).min(remaining as u64) as usize);
            match len {
                Some(n) => {
                    for _ in 0..n {
                        items.push(decode_value(d, depth + 1)?);
                    }
                }
                None => loop {
                    if d.datatype()? == Type::Break {
                        d.skip()?;
                        break;
                    }
                    items.push(decode_value(d, depth + 1)?);
                },
            }
            Value::Array(items)
        }
        Type::Map | Type::MapIndef => {
            let len = d.map()?;
            let mut entries =
                Vec::with_capacity(len.unwrap_or(0).min(remaining as u64 / 2) as usize);
            match len {
                Some(n) => {
                    for _ in 0..n {
                        let k = decode_value(d, depth + 1)?;
                        let v = decode_value(d, depth + 1)?;
                        entries.push((k, v));
                    }
                }
                None => loop {
                    if d.datatype()? == Type::Break {
                        d.skip()?;
                        break;
                    }
                    let k = decode_value(d, depth + 1)?;
                    let v = decode_value(d, depth + 1)?;
                    entries.push((k, v));
                },
            }
            Value::Map(entries)
        }
        Type::Tag => {
            let t = d.tag()?;
            Value::Tag(t.as_u64(), Box::new(decode_value(d, depth + 1)?))
        }
        Type::Break => return Err(err("unexpected break")),
        Type::Unknown(b) => {
            use alloc::format;
            return Err(CborError(format!("unknown initial byte {b:#04x}")));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_hex;
    use alloc::vec;

    fn hex(v: &Value) -> String {
        crate::to_hex(&v.to_canonical())
    }

    #[test]
    fn shortest_integers() {
        assert_eq!(hex(&Value::from(0u64)), "00");
        assert_eq!(hex(&Value::from(23u64)), "17");
        assert_eq!(hex(&Value::from(24u64)), "1818");
        assert_eq!(hex(&Value::from(255u64)), "18ff");
        assert_eq!(hex(&Value::from(256u64)), "190100");
        assert_eq!(hex(&Value::from(65536u64)), "1a00010000");
        assert_eq!(hex(&Value::from(1u64 << 32)), "1b0000000100000000");
        assert_eq!(hex(&Value::from(-1i64)), "20");
        assert_eq!(hex(&Value::from(-480i64)), "3901df");
        assert_eq!(hex(&Value::Integer(INT_MIN)), "3bffffffffffffffff");
        assert_eq!(hex(&Value::Integer(INT_MAX)), "1bffffffffffffffff");
    }

    #[test]
    fn canonical_key_order() {
        // Shorter keys first, then bytewise.
        let m = Value::Map(vec![
            (Value::from("bb"), Value::from(1u64)),
            (Value::from("a"), Value::from(2u64)),
            (Value::from("ab"), Value::from(3u64)),
            (Value::from(10u64), Value::from(4u64)),
        ]);
        assert_eq!(hex(&m), "a40a046161026261620362626201");
    }

    #[test]
    fn shortest_floats() {
        assert_eq!(hex(&Value::Float(0.0)), "f90000");
        assert_eq!(hex(&Value::Float(1.5)), "f93e00");
        assert_eq!(hex(&Value::Float(100000.0)), "fa47c35000");
        assert_eq!(hex(&Value::Float(1.1)), "fb3ff199999999999a");
        assert_eq!(hex(&Value::Float(f64::INFINITY)), "f97c00");
        assert_eq!(hex(&Value::Float(f64::NAN)), "f97e00");
    }

    #[test]
    fn decodes_indefinite_and_noncanonical() {
        // [_ 1, [2, 3]] with indefinite outer array
        let v =
            Value::decode(&from_hex("9f018202 03ff".replace(' ', "").as_str()).unwrap()).unwrap();
        assert_eq!(
            v,
            Value::Array(vec![
                Value::from(1u64),
                Value::Array(vec![Value::from(2u64), Value::from(3u64)])
            ])
        );
        // non-shortest int 0x1800 == 0
        assert_eq!(Value::decode(&[0x18, 0x00]).unwrap(), Value::from(0u64));
        // indefinite text "ab" "c"
        let v =
            Value::decode(&from_hex("7f62616261 63ff".replace(' ', "").as_str()).unwrap()).unwrap();
        assert_eq!(v, Value::from("abc"));
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        assert!(Value::decode(&[]).is_err());
        assert!(Value::decode(&[0xff]).is_err());
        assert!(Value::decode(&[0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).is_err());
        assert!(Value::decode(&[0x62, 0xff, 0xfe]).is_err()); // bad utf-8
        let deep = vec![0x81u8; 100];
        assert!(Value::decode(&deep).is_err());
        assert!(Value::decode_exact(&[0x01, 0x02]).is_err());
        assert_eq!(Value::decode(&[0x01, 0x02]).unwrap(), Value::from(1u64));
    }

    #[test]
    fn map_get() {
        let m = Value::Map(vec![(Value::from("k"), Value::from(true))]);
        assert_eq!(m.get("k"), Some(&Value::Bool(true)));
        assert_eq!(m.get("x"), None);
        assert_eq!(Value::Null.get("k"), None);
    }
}
