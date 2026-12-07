//! Consistent Overhead Byte Stuffing.
//!
//! The encoder is a byte-exact port of `cobs_encode` in `tools/m80link.py`. Note one detail that
//! differs from some COBS implementations: after a run of 254 non-zero bytes the reference *always*
//! closes the block and opens a new one, so input ending in exactly 254 non-zero bytes produces a
//! trailing `0x01` code byte. The decoder accepts both forms.

use alloc::vec::Vec;
use core::fmt;

/// Error returned by [`decode`] for malformed input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CobsError {
    /// A `0x00` byte appeared inside the encoded data.
    ZeroByte,
    /// A code byte points past the end of the input.
    Truncated,
}

impl fmt::Display for CobsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CobsError::ZeroByte => f.write_str("zero byte inside COBS block"),
            CobsError::Truncated => f.write_str("truncated COBS block"),
        }
    }
}

impl core::error::Error for CobsError {}

/// Upper bound of the encoded length (without the trailing frame delimiter) for `n` input bytes.
pub const fn max_encoded_len(n: usize) -> usize {
    n + n / 254 + 1
}

/// Appends the COBS encoding of `data` to `out` (no trailing `0x00`).
pub fn encode_into(data: &[u8], out: &mut Vec<u8>) {
    out.reserve(max_encoded_len(data.len()));
    let mut code_idx = out.len();
    out.push(0);
    let mut code: u8 = 1;
    for &b in data {
        if b == 0 {
            out[code_idx] = code;
            code_idx = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(b);
            code += 1;
            if code == 0xFF {
                out[code_idx] = code;
                code_idx = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_idx] = code;
}

/// Returns the COBS encoding of `data` (no trailing `0x00`).
pub fn encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    encode_into(data, &mut out);
    out
}

/// Appends the decoding of one COBS block (without its trailing `0x00`) to `out`.
pub fn decode_into(data: &[u8], out: &mut Vec<u8>) -> Result<(), CobsError> {
    let n = data.len();
    let mut i = 0;
    while i < n {
        let code = data[i] as usize;
        if code == 0 {
            return Err(CobsError::ZeroByte);
        }
        if i + code > n {
            return Err(CobsError::Truncated);
        }
        let block = &data[i + 1..i + code];
        if block.contains(&0) {
            return Err(CobsError::ZeroByte);
        }
        out.extend_from_slice(block);
        i += code;
        if code != 0xFF && i < n {
            out.push(0);
        }
    }
    Ok(())
}

/// Decodes one COBS block (without its trailing `0x00`).
pub fn decode(data: &[u8]) -> Result<Vec<u8>, CobsError> {
    let mut out = Vec::with_capacity(data.len());
    decode_into(data, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn known_encodings() {
        assert_eq!(encode(&[]), vec![0x01]);
        assert_eq!(encode(&[0x00]), vec![0x01, 0x01]);
        assert_eq!(encode(&[0x00, 0x00]), vec![0x01, 0x01, 0x01]);
        assert_eq!(
            encode(&[0x11, 0x22, 0x00, 0x33]),
            vec![0x03, 0x11, 0x22, 0x02, 0x33]
        );
        assert_eq!(
            encode(&[0x11, 0x00, 0x00, 0x00]),
            vec![0x02, 0x11, 0x01, 0x01, 0x01]
        );
    }

    #[test]
    fn full_run_gets_trailing_block_like_reference() {
        let data = vec![0xABu8; 254];
        let enc = encode(&data);
        assert_eq!(enc.len(), 256);
        assert_eq!(enc[0], 0xFF);
        assert_eq!(enc[255], 0x01);
        assert_eq!(decode(&enc).unwrap(), data);
        // The shorter, also-valid form (no trailing block) decodes to the same bytes.
        assert_eq!(decode(&enc[..255]).unwrap(), data);
    }

    #[test]
    fn rejects_malformed() {
        assert_eq!(decode(&[0x00]), Err(CobsError::ZeroByte));
        assert_eq!(decode(&[0x05, 1, 2]), Err(CobsError::Truncated));
        assert_eq!(decode(&[0x03, 1, 0]), Err(CobsError::ZeroByte));
    }

    #[test]
    fn max_len_bound_holds() {
        for n in [0usize, 1, 253, 254, 255, 508, 4096] {
            let data = vec![0x7Fu8; n];
            assert!(encode(&data).len() <= max_encoded_len(n));
        }
    }
}
