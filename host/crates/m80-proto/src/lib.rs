//! M80 Link protocol v1 — the wire format spoken between the MASS80 screen module ("device") and the
//! computer-side service ("host"). See `docs/protocol/` in the repository root (authoritative) and
//! `tools/m80link.py` (reference implementation).
//!
//! Layers, bottom-up:
//!
//! * [`crc`] — CRC-16/CCITT-FALSE.
//! * [`cobs`] — Consistent Overhead Byte Stuffing, byte-compatible with the Python reference
//!   (including its trailing `0x01` block after a full 254-byte run).
//! * [`frame`] — header + payload + CRC, encode to wire bytes / decode from one COBS block.
//! * [`deframer`] — streaming receiver: resynchronises on `0x00`, silently drops corrupt frames.
//! * [`cbor`] — a small CBOR [`Value`](cbor::Value) model with *canonical* (RFC 8949 deterministic)
//!   encoding, built on `minicbor`.
//! * [`msg`] — the typed-payload machinery ([`Message`], [`Request`], error codes).
//! * [`chan`] — channel ids and one module per channel with its method ids and typed payloads
//!   (`chan::control`, `chan::system`, ...; see `docs/protocol/chan-<n>-<name>.md`).
//!
//! The crate is `no_std` (it needs `alloc`); the default `std` feature only enables `std` support in
//! dependencies.
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(missing_docs)]

extern crate alloc;

/// Declares the channel modules listed in `chan/mod.rs` (one line each).
macro_rules! channel_modules {
    ($($m:ident),* $(,)?) => {
        $(pub mod $m;)*
        /// `(module name, channel id)` of every channel module, in registry order.
        pub const MODULES: &[(&str, u8)] = &[$((stringify!($m), $m::ID)),*];
    };
}

pub mod cbor;
pub mod chan;
pub mod cobs;
pub mod crc;
pub mod deframer;
pub mod frame;
pub mod msg;

pub use cbor::Value;
pub use deframer::Deframer;
pub use frame::{Frame, FrameError, Kind};
pub use msg::{ErrorCode, Message, PayloadError, Request};

/// Protocol major version carried in every frame (`ver` byte).
pub const VERSION: u8 = 1;
/// Maximum decoded frame size (header + payload + CRC) before negotiation.
pub const MAX_FRAME: usize = 4096;
/// Size of the fixed header: ver, chan, kind, seq (2), method (2).
pub const HEADER_LEN: usize = 7;
/// Size of the trailing CRC.
pub const CRC_LEN: usize = 2;
/// Smallest valid decoded frame (empty payload).
pub const MIN_FRAME: usize = HEADER_LEN + CRC_LEN;
/// Floor for the negotiated `max_frame` (v1 clarifications): `max_frame = min(host, device)` and never
/// below 256; a side that cannot honour 256 fails the handshake. HELLO itself must fit in 256 bytes.
pub const MIN_NEGOTIATED_FRAME: usize = 256;

/// Lowercase hex encoding helper (used by tests, logs and the IPC layer).
pub fn to_hex(bytes: &[u8]) -> alloc::string::String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = alloc::string::String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xF) as usize] as char);
    }
    s
}

/// Parses lowercase or uppercase hex. Returns `None` on odd length or a non-hex digit.
pub fn from_hex(s: &str) -> Option<alloc::vec::Vec<u8>> {
    fn nib(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    let b = s.as_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    b.chunks(2)
        .map(|p| Some((nib(p[0])? << 4) | nib(p[1])?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let v = [0u8, 1, 0xab, 0xff];
        assert_eq!(to_hex(&v), "0001abff");
        assert_eq!(from_hex("0001ABff").unwrap(), v);
        assert!(from_hex("abc").is_none());
        assert!(from_hex("zz").is_none());
    }

    #[test]
    fn dynamic_channel_range() {
        assert!(!chan::is_dynamic(chan::KEYBOARD));
        assert!(chan::is_dynamic(16));
        assert!(chan::is_dynamic(254));
        assert!(!chan::is_dynamic(chan::LOG));
        // v1 clarifications: host even, device odd.
        assert!(chan::is_host_allocated(16) && chan::is_host_allocated(254));
        assert!(!chan::is_host_allocated(17) && !chan::is_host_allocated(4));
        assert!(chan::is_device_allocated(17) && chan::is_device_allocated(253));
        assert!(!chan::is_device_allocated(255) && !chan::is_device_allocated(15));
        assert_eq!(chan::device_allocated().count(), 119);
        assert_eq!(chan::host_allocated().count(), 120);
        assert_eq!(chan::device_allocated().last(), Some(253));
        assert_eq!(chan::host_allocated().last(), Some(254));
    }
}
