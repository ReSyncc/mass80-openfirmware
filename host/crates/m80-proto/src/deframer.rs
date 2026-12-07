//! Streaming receiver. Feed it arbitrary chunks of the byte stream; it yields every valid frame and
//! silently drops anything corrupt (bad COBS, length, CRC, version or kind), resynchronising on the
//! next `0x00`.
//!
//! Improvement over the Python reference: when the receive buffer overflows, the deframer discards
//! everything up to the next `0x00` instead of starting a new (necessarily garbage) frame mid-block.

use alloc::vec::Vec;

use crate::{cobs, frame::Frame, MAX_FRAME};

/// Counters for diagnostics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DeframerStats {
    /// Frames successfully decoded.
    pub frames: u64,
    /// Frames dropped (corrupt or oversized).
    pub dropped: u64,
}

/// Streaming COBS deframer.
#[derive(Debug)]
pub struct Deframer {
    buf: Vec<u8>,
    scratch: Vec<u8>,
    max_frame: usize,
    max_encoded: usize,
    discarding: bool,
    stats: DeframerStats,
}

impl Default for Deframer {
    fn default() -> Self {
        Self::new(MAX_FRAME)
    }
}

impl Deframer {
    /// Creates a deframer accepting decoded frames up to `max_frame` bytes.
    pub fn new(max_frame: usize) -> Deframer {
        // Same bound as the reference: MAX_FRAME + MAX_FRAME // 254 + 2.
        let max_encoded = max_frame + max_frame / 254 + 2;
        Deframer {
            buf: Vec::with_capacity(256),
            scratch: Vec::new(),
            max_frame,
            max_encoded,
            discarding: false,
            stats: DeframerStats::default(),
        }
    }

    /// Diagnostic counters.
    pub fn stats(&self) -> DeframerStats {
        self.stats
    }

    /// Discards any partially received frame (e.g. after a reconnect).
    pub fn reset(&mut self) {
        self.buf.clear();
        self.discarding = false;
    }

    /// Feeds bytes, invoking `on_frame` for each valid frame in order.
    pub fn feed_with(&mut self, data: &[u8], mut on_frame: impl FnMut(Frame)) {
        let mut rest = data;
        while !rest.is_empty() {
            match rest.iter().position(|&b| b == 0) {
                None => {
                    self.push_bytes(rest);
                    return;
                }
                Some(i) => {
                    self.push_bytes(&rest[..i]);
                    rest = &rest[i + 1..];
                    if self.discarding {
                        self.discarding = false;
                        self.buf.clear();
                        continue;
                    }
                    if self.buf.is_empty() {
                        continue; // back-to-back delimiters are harmless
                    }
                    self.scratch.clear();
                    let ok = cobs::decode_into(&self.buf, &mut self.scratch).is_ok();
                    self.buf.clear();
                    match ok
                        .then(|| Frame::from_decoded(&self.scratch, self.max_frame).ok())
                        .flatten()
                    {
                        Some(f) => {
                            self.stats.frames += 1;
                            on_frame(f);
                        }
                        None => self.stats.dropped += 1,
                    }
                }
            }
        }
    }

    /// Feeds bytes and collects the decoded frames.
    pub fn feed(&mut self, data: &[u8]) -> Vec<Frame> {
        let mut out = Vec::new();
        self.feed_with(data, |f| out.push(f));
        out
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        if self.discarding || bytes.is_empty() {
            return;
        }
        if self.buf.len() + bytes.len() > self.max_encoded {
            self.buf.clear();
            self.discarding = true;
            self.stats.dropped += 1;
            return;
        }
        self.buf.extend_from_slice(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Kind;
    use alloc::vec;

    fn wire(seq: u16) -> Vec<u8> {
        Frame::new(1, Kind::Evt, seq, 1, vec![0xa0])
            .encode()
            .unwrap()
    }

    #[test]
    fn byte_at_a_time() {
        let mut d = Deframer::default();
        let mut stream = wire(1);
        stream.extend(wire(2));
        let mut got = vec![];
        for b in stream {
            got.extend(d.feed(&[b]));
        }
        assert_eq!(got.iter().map(|f| f.seq).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(d.stats().frames, 2);
    }

    #[test]
    fn resyncs_after_garbage() {
        let mut d = Deframer::default();
        let mut stream = vec![0x13, 0x37, 0x42, 0x00];
        stream.extend(wire(7));
        let got = d.feed(&stream);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].seq, 7);
        assert_eq!(d.stats().dropped, 1);
    }

    #[test]
    fn mid_frame_start_is_dropped_then_recovers() {
        let mut d = Deframer::default();
        let w = wire(3);
        let mut stream = w[w.len() / 2..].to_vec();
        stream.extend(wire(4));
        let got = d.feed(&stream);
        assert_eq!(got.iter().map(|f| f.seq).collect::<Vec<_>>(), vec![4]);
    }

    #[test]
    fn oversized_block_discarded_until_delimiter() {
        let mut d = Deframer::new(64);
        let mut stream = vec![0x05u8; 1000];
        stream.push(0);
        stream.extend(wire(9));
        let got = d.feed(&stream);
        assert_eq!(got.iter().map(|f| f.seq).collect::<Vec<_>>(), vec![9]);
        assert_eq!(d.stats().dropped, 1);
    }

    #[test]
    fn reset_drops_partial() {
        let mut d = Deframer::default();
        let w = wire(5);
        assert!(d.feed(&w[..3]).is_empty());
        d.reset();
        assert!(d.feed(&w[3..]).is_empty());
        assert_eq!(d.feed(&wire(6)).len(), 1);
    }
}
