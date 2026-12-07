//! R3 of the clock contract (`docs/contracts/clock/README.md` "On the computer"): while linked, the
//! feature observes the computer's clocks every [`CHECK_EVERY`] and sends TIME_SET at once when the
//! zone differs from the last one sent (`zone`: DST on a computer that sends only `tz_min`, travel, a
//! changed system zone) or when the wall clock moved by more than [`JUMP_MS`] more or less than the
//! monotonic clock since the previous observation (`jump`: an NTP step, a manual change, a wake from
//! sleep). [`decide`] is the decision, a pure function (`docs/contracts/clock/fixtures/resync_cases.json`).

use std::time::Duration;

/// How often the clocks are observed while linked (fixed; R3 needs no configuration).
pub const CHECK_EVERY: Duration = Duration::from_secs(60);

/// A wall clock that moved by more than this many ms more or less than the monotonic clock jumped
/// (exactly this much does not).
pub const JUMP_MS: u64 = 2000;

/// The zone part of a TIME_SET: the UTC offset and the zone rule (`timesync::current`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    /// UTC offset in minutes.
    pub tz_min: i32,
    /// The POSIX rule (or the IANA name where there is none); None when the computer gives neither.
    pub tz: Option<String>,
}

/// One reading of the computer's two clocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// Wall clock, Unix ms.
    pub wall_ms: u64,
    /// A monotonic clock, ms from any origin (does not move with the wall clock).
    pub mono_ms: u64,
}

/// Why a TIME_SET is due now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The offset or the rule differs from the last one sent.
    Zone,
    /// The wall clock jumped against the monotonic clock.
    Jump,
}

impl Why {
    /// `zone` | `jump` (the fixtures' `why`).
    pub fn as_str(self) -> &'static str {
        match self {
            Why::Zone => "zone",
            Why::Jump => "jump",
        }
    }
}

/// The R3 decision for the observation `now` with zone `zone`: [`Why::Zone`] when the zone differs
/// from `last_sent` (checked first), else [`Why::Jump`] when, since `prev`, the wall clock moved by
/// more than [`JUMP_MS`] more or less than the monotonic clock; None otherwise. Without a TIME_SET
/// sent in this session there is no zone to compare with, and without a previous observation no jump.
pub fn decide(
    last_sent: Option<&Zone>,
    prev: Option<Reading>,
    now: Reading,
    zone: &Zone,
) -> Option<Why> {
    if last_sent.is_some_and(|z| z != zone) {
        return Some(Why::Zone);
    }
    let prev = prev?;
    let wall = i128::from(now.wall_ms) - i128::from(prev.wall_ms);
    let mono = i128::from(now.mono_ms) - i128::from(prev.mono_ms);
    ((wall - mono).unsigned_abs() > u128::from(JUMP_MS)).then_some(Why::Jump)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(tz_min: i32, tz: Option<&str>) -> Zone {
        Zone {
            tz_min,
            tz: tz.map(str::to_owned),
        }
    }

    const MST: &str = "MST7MDT,M3.2.0,M11.1.0";

    #[test]
    fn zone_first_then_jump() {
        let prev = Reading {
            wall_ms: 1_000_000,
            mono_ms: 5_000,
        };
        let at = |wall_ms, mono_ms| Reading { wall_ms, mono_ms };
        let z = zone(-420, Some(MST));
        let same = Some(&z);
        assert_eq!(decide(same, Some(prev), at(1_060_000, 65_000), &z), None);
        assert_eq!(decide(same, Some(prev), at(1_062_000, 65_000), &z), None, "exactly 2000");
        assert_eq!(decide(same, Some(prev), at(1_062_001, 65_000), &z), Some(Why::Jump));
        assert_eq!(decide(same, Some(prev), at(1_057_999, 65_000), &z), Some(Why::Jump), "back");
        // the wall clock standing still while the monotonic one runs is a jump too
        assert_eq!(decide(same, Some(prev), at(1_000_000, 65_000), &z), Some(Why::Jump));
        let other = zone(-360, Some(MST));
        assert_eq!(decide(same, Some(prev), at(1_065_000, 65_000), &other), Some(Why::Zone));
        assert_eq!(decide(same, Some(prev), at(1_060_000, 65_000), &zone(-420, None)), Some(Why::Zone));
        // nothing to compare with
        assert_eq!(decide(None, Some(prev), at(1_060_000, 65_000), &other), None);
        assert_eq!(decide(same, None, at(9_000_000, 65_000), &z), None);
        assert_eq!(decide(None, None, at(9_000_000, 65_000), &other), None);
        assert_eq!((Why::Zone.as_str(), Why::Jump.as_str()), ("zone", "jump"));
    }
}
