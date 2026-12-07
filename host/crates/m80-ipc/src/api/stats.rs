//! Stats pushed to the device (`host/docs/ipc/stats.md`): the `stats` topic, the stream settings
//! reported by `status`, and which stats the keyboard shows, their order and cadence
//! (`stats.layout.*`, `docs/contracts/gaps1/README.md` "Rows 10 and 11").

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// The layout: which stats the keyboard shows, in order, and the cadence.
    pub const STATS_LAYOUT_GET: &str = "stats.layout.get";
    /// Change the layout (all or nothing); answers the layout after the change.
    pub const STATS_LAYOUT_SET: &str = "stats.layout.set";
}

/// Notification method names.
pub mod notify {
    /// Stats pushed to the device ([`super::StatsSnapshot`]). Topic `stats`.
    pub const STATS: &str = "stats";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["stats"];

/// STATS stream settings as requested by the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsStream {
    /// True while stats are being pushed.
    pub active: bool,
    /// Push interval, ms.
    pub interval_ms: u32,
    /// Subset of keys requested by the device (`null` = all).
    pub keys: Option<Vec<String>>,
}

/// One stats sample, in device-protocol units (also the `stats` notification payload).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatsSnapshot {
    /// Total CPU usage, percent ×10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<u32>,
    /// Per-core usage, percent ×10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_cores: Option<Vec<u32>>,
    /// CPU frequency, MHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_mhz: Option<u32>,
    /// CPU temperature, °C ×10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_temp: Option<i32>,
    /// GPU usage, percent ×10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<u32>,
    /// GPU temperature, °C ×10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_temp: Option<i32>,
    /// GPU memory used, MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_used: Option<u32>,
    /// GPU memory total, MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_total: Option<u32>,
    /// RAM used, MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_used: Option<u32>,
    /// RAM total, MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_total: Option<u32>,
    /// Upload rate, bytes/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_up: Option<u64>,
    /// Download rate, bytes/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_down: Option<u64>,
    /// Sample time, Unix ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<u64>,
}

/// A stat the keyboard can show (one card of its Stats screen; the contract's "Stat ids").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatId {
    /// CPU: `cpu` %, `cpu_mhz` GHz · `cpu_temp` °C.
    Cpu,
    /// GPU ACTIVE: `gpu` %, `gpu_temp`.
    Gpu,
    /// MEMORY: `mem_used` of `mem_total` GB.
    Mem,
    /// NETWORK: `net_up`, `net_down`.
    Net,
    /// CPU TEMP: `cpu_temp` °C.
    CpuTemp,
    /// GPU MEMORY: `gpu_mem_used` of `gpu_mem_total` GB.
    GpuMem,
    /// GPU TEMP: `gpu_temp` °C.
    GpuTemp,
}

impl StatId {
    /// Every stat id, in the contract's order (the four built cards first).
    pub const ALL: [StatId; 7] = [
        StatId::Cpu,
        StatId::Gpu,
        StatId::Mem,
        StatId::Net,
        StatId::CpuTemp,
        StatId::GpuMem,
        StatId::GpuTemp,
    ];

    /// The id as written on the wire, in the config and in `stats.cbor`.
    pub fn as_str(self) -> &'static str {
        match self {
            StatId::Cpu => "cpu",
            StatId::Gpu => "gpu",
            StatId::Mem => "mem",
            StatId::Net => "net",
            StatId::CpuTemp => "cpu_temp",
            StatId::GpuMem => "gpu_mem",
            StatId::GpuTemp => "gpu_temp",
        }
    }

    /// The id named `s`, if it is one of [`StatId::ALL`].
    pub fn parse(s: &str) -> Option<StatId> {
        StatId::ALL.into_iter().find(|id| id.as_str() == s)
    }
}

impl std::fmt::Display for StatId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The cadences a client may choose (`interval_ms`).
pub const INTERVALS_MS: [u32; 3] = [1000, 2000, 5000];
/// At most this many stats are shown (the keyboard's 2 × 2 grid).
pub const MAX_SHOWN: usize = 4;

/// Result of `stats.layout.get` / `stats.layout.set`: which stats the keyboard shows (1 to 4
/// distinct ids, in screen order) and the STATS cadence the device asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsLayout {
    /// The stats shown, position 1 to 4.
    pub shown: Vec<StatId>,
    /// 1000, 2000 or 5000.
    pub interval_ms: u32,
}

impl Default for StatsLayout {
    /// The layout of a computer that never chose one (`cpu`, `gpu`, `mem`, `net` at 1000 ms): what
    /// the device uses when the profile has no `stats.cbor`.
    fn default() -> Self {
        StatsLayout {
            shown: vec![StatId::Cpu, StatId::Gpu, StatId::Mem, StatId::Net],
            interval_ms: 1000,
        }
    }
}

/// `stats.layout.set` params: at least one member. The service refuses a bad value with `-32602`
/// and `data.key` `shown` or `interval_ms` (also `shown` when neither is given).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatsLayoutSetParams {
    /// The new stats shown, in screen order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Vec<StatId>>,
    /// The new cadence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stat_ids_round_trip_their_names() {
        let names: Vec<&str> = StatId::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(
            names,
            ["cpu", "gpu", "mem", "net", "cpu_temp", "gpu_mem", "gpu_temp"]
        );
        for id in StatId::ALL {
            assert_eq!(StatId::parse(id.as_str()), Some(id));
            assert_eq!(serde_json::to_value(id).unwrap(), json!(id.as_str()));
            assert_eq!(id.to_string(), id.as_str());
        }
        assert_eq!(StatId::parse("fan"), None);
        assert!(serde_json::from_value::<StatId>(json!("fan")).is_err());
    }

    #[test]
    fn layout_default_and_set_params() {
        assert_eq!(
            serde_json::to_value(StatsLayout::default()).unwrap(),
            json!({"shown": ["cpu", "gpu", "mem", "net"], "interval_ms": 1000})
        );
        let p = StatsLayoutSetParams {
            interval_ms: Some(2000),
            ..Default::default()
        };
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({"interval_ms": 2000}));
        let back: StatsLayoutSetParams =
            serde_json::from_value(json!({"shown": ["mem", "gpu_temp"]})).unwrap();
        assert_eq!(back.shown, Some(vec![StatId::Mem, StatId::GpuTemp]));
        assert_eq!(back.interval_ms, None);
    }
}
