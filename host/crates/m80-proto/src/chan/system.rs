//! Channel 1 — system: host metrics pushed to the device.

use alloc::string::String;
use alloc::vec::Vec;

use crate::msg::{cbor_map, request, Ack};
use crate::chan::SYSTEM;

/// Channel id.
pub const ID: u8 = crate::chan::SYSTEM;

/// Method ids on the system channel.
pub mod method {
    /// host→dev EVT carrying [`super::Stats`].
    pub const STATS: u16 = 1;
    /// dev→host REQ carrying [`super::Subscribe`].
    pub const SUBSCRIBE: u16 = 2;
}

/// Every key the STATS map may carry, in documentation order.
pub const STATS_KEYS: &[&str] = &[
    "cpu",
    "cpu_cores",
    "cpu_mhz",
    "cpu_temp",
    "gpu",
    "gpu_temp",
    "gpu_mem_used",
    "gpu_mem_total",
    "mem_used",
    "mem_total",
    "net_up",
    "net_down",
    "ts",
];

/// Default STATS cadence when the device has not subscribed.
pub const DEFAULT_INTERVAL_MS: u32 = 1000;

cbor_map! {
    /// STATS event payload. Every key is optional — the device shows what it gets.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct Stats {
        /// Total CPU usage, percent ×10 (0–1000).
        pub cpu: Option<u32>,
        /// Per-core usage, percent ×10.
        pub cpu_cores: Option<Vec<u32>>,
        /// CPU frequency, MHz.
        pub cpu_mhz: Option<u32>,
        /// CPU temperature, °C ×10.
        pub cpu_temp: Option<i32>,
        /// GPU usage, percent ×10.
        pub gpu: Option<u32>,
        /// GPU temperature, °C ×10.
        pub gpu_temp: Option<i32>,
        /// GPU memory in use, MiB.
        pub gpu_mem_used: Option<u32>,
        /// GPU memory total, MiB.
        pub gpu_mem_total: Option<u32>,
        /// RAM in use, MiB.
        pub mem_used: Option<u32>,
        /// RAM total, MiB.
        pub mem_total: Option<u32>,
        /// Network upload rate, bytes/s.
        pub net_up: Option<u64>,
        /// Network download rate, bytes/s.
        pub net_down: Option<u64>,
        /// Sample time, Unix ms.
        pub ts: Option<u64>,
    }
}

impl Stats {
    /// Removes every key not listed in `keys` (as requested by SUBSCRIBE).
    pub fn retain_keys<S: AsRef<str>>(&mut self, keys: &[S]) {
        let want = |k: &str| keys.iter().any(|s| s.as_ref() == k);
        macro_rules! keep {
            ($($f:ident),*) => {$( if !want(stringify!($f)) { self.$f = None; } )*};
        }
        keep!(
            cpu,
            cpu_cores,
            cpu_mhz,
            cpu_temp,
            gpu,
            gpu_temp,
            gpu_mem_used,
            gpu_mem_total,
            mem_used,
            mem_total,
            net_up,
            net_down,
            ts
        );
    }
}

cbor_map! {
    /// SUBSCRIBE request (dev→host). `interval_ms == 0` stops the stream.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Subscribe {
        /// Requested cadence in ms; 0 stops.
        pub interval_ms: u32,
        /// Optional subset of STATS keys.
        pub keys: Option<Vec<String>>,
    }
}

request!(Subscribe, SYSTEM, method::SUBSCRIBE, Ack);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::Message;
    use alloc::vec;

    #[test]
    fn empty_stats_is_empty_map() {
        assert_eq!(Stats::default().encode(), vec![0xa0]);
    }

    #[test]
    fn retain_keys_filters() {
        let mut s = Stats {
            cpu: Some(1),
            mem_used: Some(2),
            ts: Some(3),
            ..Default::default()
        };
        s.retain_keys(&["cpu", "ts"]);
        assert_eq!(s.cpu, Some(1));
        assert_eq!(s.mem_used, None);
        assert_eq!(s.ts, Some(3));
    }

    #[test]
    fn stats_keys_list_matches_struct() {
        let mut s = Stats::default();
        s.retain_keys(STATS_KEYS);
        let full = Stats {
            cpu: Some(1),
            cpu_cores: Some(vec![1]),
            cpu_mhz: Some(1),
            cpu_temp: Some(1),
            gpu: Some(1),
            gpu_temp: Some(1),
            gpu_mem_used: Some(1),
            gpu_mem_total: Some(1),
            mem_used: Some(1),
            mem_total: Some(1),
            net_up: Some(1),
            net_down: Some(1),
            ts: Some(1),
        };
        let mut f2 = full.clone();
        f2.retain_keys(STATS_KEYS);
        assert_eq!(f2, full);
        let m = full.to_value();
        assert_eq!(m.as_map().unwrap().len(), STATS_KEYS.len());
        for k in STATS_KEYS {
            assert!(m.get(k).is_some(), "{k}");
        }
    }
}
