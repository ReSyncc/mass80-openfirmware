//! The computer's clocks as the time feature reads them: what a TIME_SET carries now and a
//! monotonic clock (R3, [`super::resync`]). The service uses [`SystemClock`]; tests put their own
//! [`HostClock`] into `ServiceOptions::extensions` as a [`HostClockSource`].

use std::sync::Arc;
use std::time::Instant;

use m80_proto::chan::control::TimeSet;

use super::timesync;

/// The computer's clocks.
pub trait HostClock: Send + Sync + std::fmt::Debug + 'static {
    /// What a TIME_SET would carry now: the wall clock (Unix ms), the UTC offset and the zone rule.
    fn now(&self) -> TimeSet;
    /// A monotonic clock in ms from any origin: it never moves with the wall clock (an NTP step, a
    /// manual change). Where it stands still while the computer sleeps, a wake is seen as a jump.
    fn mono_ms(&self) -> u64;
}

/// The real clocks: [`timesync::current`] and the process's monotonic clock (`std::time::Instant`,
/// which on macOS and Linux does not count while the computer sleeps).
#[derive(Debug)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// The monotonic clock counts from now.
    pub fn new() -> SystemClock {
        SystemClock {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> SystemClock {
        SystemClock::new()
    }
}

impl HostClock for SystemClock {
    fn now(&self) -> TimeSet {
        timesync::current()
    }

    fn mono_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// The clocks the time feature reads (default [`SystemClock`]); **tests** insert one into
/// `ServiceOptions::extensions`, the service binary never does.
#[derive(Debug, Clone)]
pub struct HostClockSource(pub Arc<dyn HostClock>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_clock_reads_the_computer() {
        let c = SystemClock::new();
        let a = c.mono_ms();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(c.mono_ms() >= a + 5);
        let t = c.now();
        let sys = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert!(t.unix_ms.abs_diff(sys) < 5_000);
    }
}
