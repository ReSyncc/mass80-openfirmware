//! Frame layout (decoded, little-endian):
//!
//! | off | size | field |
//! |---|---|---|
//! | 0 | 1 | `ver` (= [`VERSION`]) |
//! | 1 | 1 | `chan` |
//! | 2 | 1 | `kind` |
//! | 3 | 2 | `seq` |
//! | 5 | 2 | `method` |
//! | 7 | n | `payload` (one CBOR item or empty) |
//! | 7+n | 2 | CRC-16/CCITT-FALSE over bytes `0..7+n` |
//!
//! On the wire each decoded frame is COBS-encoded and followed by a single `0x00`.

use alloc::vec::Vec;
use core::fmt;

use crate::{cobs, crc, CRC_LEN, HEADER_LEN, MAX_FRAME, MIN_FRAME, VERSION};

/// Frame kind (`kind` byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Request; expects exactly one RSP or ERR with the same `seq`.
    Req = 0,
    /// Successful response to a REQ.
    Rsp = 1,
    /// Event; never answered. `seq` is a free-running counter.
    Evt = 2,
    /// Error response to a REQ; payload `{"code": uint, "msg": text}`.
    Err = 3,
}

impl Kind {
    /// Parses the `kind` byte.
    pub const fn from_u8(v: u8) -> Option<Kind> {
        match v {
            0 => Some(Kind::Req),
            1 => Some(Kind::Rsp),
            2 => Some(Kind::Evt),
            3 => Some(Kind::Err),
            _ => None,
        }
    }
}

/// A decoded frame. `payload` holds the raw CBOR bytes (possibly empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Channel id.
    pub chan: u8,
    /// Frame kind.
    pub kind: Kind,
    /// Sequence number (requester-chosen for REQ, echoed in RSP/ERR, free-running for EVT).
    pub seq: u16,
    /// Method id; meaning depends on `chan`.
    pub method: u16,
    /// Raw CBOR payload; empty means "no payload".
    pub payload: Vec<u8>,
}

/// Why a frame could not be encoded or decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// The COBS block was malformed.
    Cobs(cobs::CobsError),
    /// Decoded length below [`MIN_FRAME`] or above the limit.
    BadLength(usize),
    /// CRC mismatch.
    BadCrc,
    /// `ver` byte is not [`VERSION`].
    BadVersion(u8),
    /// `kind` byte is not 0..=3.
    BadKind(u8),
    /// Encoding would exceed the maximum frame size.
    TooLarge {
        /// Size the frame would have.
        size: usize,
        /// Applicable limit.
        max: usize,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Cobs(e) => write!(f, "cobs: {e}"),
            FrameError::BadLength(n) => write!(f, "bad decoded length {n}"),
            FrameError::BadCrc => f.write_str("crc mismatch"),
            FrameError::BadVersion(v) => write!(f, "unsupported protocol version {v}"),
            FrameError::BadKind(k) => write!(f, "unknown frame kind {k}"),
            FrameError::TooLarge { size, max } => {
                write!(f, "frame of {size} bytes exceeds maximum of {max}")
            }
        }
    }
}

impl core::error::Error for FrameError {}

impl From<cobs::CobsError> for FrameError {
    fn from(e: cobs::CobsError) -> Self {
        FrameError::Cobs(e)
    }
}

impl Frame {
    /// Builds a frame.
    pub fn new(chan: u8, kind: Kind, seq: u16, method: u16, payload: Vec<u8>) -> Frame {
        Frame {
            chan,
            kind,
            seq,
            method,
            payload,
        }
    }

    /// Decoded size of this frame (header + payload + CRC).
    pub fn decoded_len(&self) -> usize {
        HEADER_LEN + self.payload.len() + CRC_LEN
    }

    /// Largest payload that fits a frame limit of `max_frame` decoded bytes.
    pub const fn max_payload(max_frame: usize) -> usize {
        max_frame.saturating_sub(MIN_FRAME)
    }

    /// Serialises header + payload + CRC (the "decoded" form, before COBS).
    pub fn to_decoded(&self) -> Vec<u8> {
        let mut d = Vec::with_capacity(self.decoded_len());
        d.push(VERSION);
        d.push(self.chan);
        d.push(self.kind as u8);
        d.extend_from_slice(&self.seq.to_le_bytes());
        d.extend_from_slice(&self.method.to_le_bytes());
        d.extend_from_slice(&self.payload);
        let c = crc::crc16(&d);
        d.extend_from_slice(&c.to_le_bytes());
        d
    }

    /// Encodes to wire bytes (COBS + trailing `0x00`) with the default 4096-byte limit.
    pub fn encode(&self) -> Result<Vec<u8>, FrameError> {
        self.encode_with_limit(MAX_FRAME)
    }

    /// Encodes to wire bytes (COBS + trailing `0x00`), rejecting frames above `max_frame`
    /// decoded bytes.
    pub fn encode_with_limit(&self, max_frame: usize) -> Result<Vec<u8>, FrameError> {
        let size = self.decoded_len();
        if size > max_frame {
            return Err(FrameError::TooLarge {
                size,
                max: max_frame,
            });
        }
        let decoded = self.to_decoded();
        let mut out = Vec::with_capacity(cobs::max_encoded_len(decoded.len()) + 1);
        cobs::encode_into(&decoded, &mut out);
        out.push(0);
        Ok(out)
    }

    /// Decodes one wire frame *without* its trailing `0x00`, with the default 4096-byte limit.
    pub fn decode(wire: &[u8]) -> Result<Frame, FrameError> {
        Self::decode_with_limit(wire, MAX_FRAME)
    }

    /// Decodes one wire frame *without* its trailing `0x00`.
    pub fn decode_with_limit(wire: &[u8], max_frame: usize) -> Result<Frame, FrameError> {
        let d = cobs::decode(wire)?;
        Self::from_decoded(&d, max_frame)
    }

    /// Parses the decoded form (header + payload + CRC). Checks are applied in the same order as the
    /// Python reference: length, CRC, version.
    pub fn from_decoded(d: &[u8], max_frame: usize) -> Result<Frame, FrameError> {
        if d.len() < MIN_FRAME || d.len() > max_frame {
            return Err(FrameError::BadLength(d.len()));
        }
        let (body, crc_bytes) = d.split_at(d.len() - CRC_LEN);
        let want = u16::from_le_bytes([crc_bytes[0], crc_bytes[1]]);
        if crc::crc16(body) != want {
            return Err(FrameError::BadCrc);
        }
        if body[0] != VERSION {
            return Err(FrameError::BadVersion(body[0]));
        }
        let kind = Kind::from_u8(body[2]).ok_or(FrameError::BadKind(body[2]))?;
        Ok(Frame {
            chan: body[1],
            kind,
            seq: u16::from_le_bytes([body[3], body[4]]),
            method: u16::from_le_bytes([body[5], body[6]]),
            payload: body[HEADER_LEN..].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn round_trip() {
        let f = Frame::new(3, Kind::Req, 0xBEEF, 0x1234, vec![1, 0, 2, 0, 0]);
        let w = f.encode().unwrap();
        assert_eq!(*w.last().unwrap(), 0);
        assert!(!w[..w.len() - 1].contains(&0));
        assert_eq!(Frame::decode(&w[..w.len() - 1]).unwrap(), f);
    }

    #[test]
    fn size_limit_is_inclusive() {
        let f = Frame::new(2, Kind::Req, 0, 4, vec![0x55; MAX_FRAME - MIN_FRAME]);
        assert_eq!(f.decoded_len(), MAX_FRAME);
        let w = f.encode().unwrap();
        assert_eq!(Frame::decode(&w[..w.len() - 1]).unwrap(), f);
        let g = Frame::new(2, Kind::Req, 0, 4, vec![0x55; MAX_FRAME - MIN_FRAME + 1]);
        assert!(matches!(g.encode(), Err(FrameError::TooLarge { .. })));
        assert!(matches!(
            f.encode_with_limit(512),
            Err(FrameError::TooLarge { max: 512, .. })
        ));
    }

    #[test]
    fn rejects_bad_crc_version_kind_length() {
        let f = Frame::new(0, Kind::Req, 1, 2, vec![]);
        let mut d = f.to_decoded();
        assert!(Frame::from_decoded(&d, MAX_FRAME).is_ok());
        d[7] ^= 1;
        assert_eq!(Frame::from_decoded(&d, MAX_FRAME), Err(FrameError::BadCrc));

        let mut d = f.to_decoded();
        d[0] = 2;
        let c = crc::crc16(&d[..7]).to_le_bytes();
        d[7..].copy_from_slice(&c);
        assert_eq!(
            Frame::from_decoded(&d, MAX_FRAME),
            Err(FrameError::BadVersion(2))
        );

        let mut d = f.to_decoded();
        d[2] = 9;
        let c = crc::crc16(&d[..7]).to_le_bytes();
        d[7..].copy_from_slice(&c);
        assert_eq!(
            Frame::from_decoded(&d, MAX_FRAME),
            Err(FrameError::BadKind(9))
        );

        assert_eq!(
            Frame::from_decoded(&[1, 0, 0, 0, 0, 0, 0, 0], MAX_FRAME),
            Err(FrameError::BadLength(8))
        );
    }
}
