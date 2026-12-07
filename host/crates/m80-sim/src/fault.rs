//! Fault injection for the simulator's link.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_link::{FaultAction, FaultInjector};
use m80_proto::Frame;
use tokio::time::Instant;

/// Faults applied to the simulated device's link. All rates are probabilities in `0.0..=1.0`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Faults {
    /// Drop outgoing (device→host) frames.
    pub drop_rate: f64,
    /// Flip a random byte in outgoing frames (the host must drop them via COBS/CRC checks).
    pub corrupt_rate: f64,
    /// Send outgoing frames twice.
    pub duplicate_rate: f64,
    /// Extra latency for every outgoing frame.
    pub delay: Duration,
    /// Ignore incoming (host→device) frames.
    pub drop_rx_rate: f64,
    /// Ignore every incoming frame (device hung).
    pub mute: bool,
    /// Flip a bit in data written by WRITE_CHUNK so WRITE_END's sha256 check fails.
    pub corrupt_storage: bool,
    /// Reject WRITE_CHUNKs with ERR 2 ("unexpected offset") without writing them, as a device
    /// that lost track would; the host must resume from the last `next` it received.
    pub reject_chunk_rate: f64,
    /// Requests `(chan, method)` the device works on for this long before it answers (e.g. a
    /// recursive DELETE on a slow card). As on m80fw, the work is done and everything else is
    /// answered meanwhile; a retry of the request while it runs gets no answer of its own.
    pub slow_requests: Vec<(u8, u16, Duration)>,
}

/// Small deterministic PRNG (xorshift64*), so fault sequences are reproducible from a seed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeds the generator (0 is remapped).
    pub fn new(seed: u64) -> Rng {
        Rng(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// True with probability `p`.
    pub fn chance(&mut self, p: f64) -> bool {
        p > 0.0 && self.unit() < p
    }

    /// Uniform in `0..n` (n > 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[derive(Debug)]
pub(crate) struct FaultState {
    pub faults: Faults,
    pub rng: Rng,
    /// Incoming frames are ignored until this instant (simulated boot time).
    pub booting_until: Option<Instant>,
}

/// The [`FaultInjector`] installed on every simulator session.
#[derive(Debug, Clone)]
pub(crate) struct SimFaults(pub Arc<Mutex<FaultState>>);

impl SimFaults {
    pub fn new(seed: u64) -> SimFaults {
        SimFaults(Arc::new(Mutex::new(FaultState {
            faults: Faults::default(),
            rng: Rng::new(seed),
            booting_until: None,
        })))
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, FaultState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl FaultInjector for SimFaults {
    fn on_send(&self, wire: &mut Vec<u8>) -> FaultAction {
        let mut st = self.lock();
        let f = st.faults.clone();
        if st.rng.chance(f.drop_rate) {
            return FaultAction::Drop;
        }
        if wire.len() > 1 && st.rng.chance(f.corrupt_rate) {
            let i = st.rng.below(wire.len() - 1);
            let x = (st.rng.below(255) + 1) as u8;
            wire[i] ^= x;
        }
        if st.rng.chance(f.duplicate_rate) {
            return FaultAction::Duplicate;
        }
        if !f.delay.is_zero() {
            return FaultAction::Delay(f.delay);
        }
        FaultAction::Send
    }

    fn on_receive(&self, _frame: &Frame) -> bool {
        let mut st = self.lock();
        if st.faults.mute {
            return false;
        }
        if let Some(t) = st.booting_until {
            if Instant::now() < t {
                return false;
            }
            st.booting_until = None;
        }
        let p = st.faults.drop_rx_rate;
        !st.rng.chance(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic_and_in_range() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            let x = a.unit();
            assert_eq!(x, b.unit());
            assert!((0.0..1.0).contains(&x));
        }
        assert!(!a.chance(0.0));
        assert!(a.chance(1.0));
        assert!(a.below(3) < 3);
    }

    #[test]
    fn corrupt_changes_exactly_one_byte_before_delimiter() {
        let f = SimFaults::new(1);
        f.lock().faults.corrupt_rate = 1.0;
        let orig = vec![5u8, 1, 2, 3, 4, 0];
        let mut w = orig.clone();
        assert_eq!(f.on_send(&mut w), FaultAction::Send);
        let diffs = w.iter().zip(&orig).filter(|(a, b)| a != b).count();
        assert_eq!(diffs, 1);
        assert_eq!(*w.last().unwrap(), 0);
    }
}
