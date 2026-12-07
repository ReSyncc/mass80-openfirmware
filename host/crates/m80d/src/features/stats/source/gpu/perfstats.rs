//! IOKit `IOAccelerator` → `PerformanceStatistics` dictionaries → [`GpuSample`] fields. Pure code:
//! `macos_sys` reads the dictionary and keeps its numeric entries ([`Props`]); everything else
//! (strings, nested dictionaries, booleans, data) is dropped there.
//!
//! Keys used (values are numbers):
//! * Apple Silicon (`AGXAccelerator*`): `In use system memory` (bytes of system memory the GPU
//!   holds; unified memory). Its `Device Utilization %` is not used (see the `gpu` module docs).
//! * AMD (`AMDRadeon*`), NVIDIA (`nvAccelerator`), Intel (`IntelAccelerator`):
//!   `Device Utilization %` (older AMD drivers: `GPU Activity(%)`), `Temperature(C)` (AMD),
//!   `vramUsedBytes` and `vramFreeBytes` (discrete GPUs).
//!
//! The Intel-Mac key names come from public `ioreg` dumps of those drivers and are unverified on
//! hardware here; a missing key just leaves its field empty.

use std::collections::BTreeMap;

use super::{bytes_to_mib, celsius_to_deci, percent_to_permille, GpuSample};

/// Numeric entries of a `PerformanceStatistics` dictionary.
pub(super) type Props = BTreeMap<String, f64>;

/// Apple Silicon: system memory in use by the GPU, bytes.
pub(super) const APPLE_IN_USE_MEMORY: &str = "In use system memory";
const UTILISATION: &[&str] = &["Device Utilization %", "GPU Activity(%)"];
const TEMPERATURE: &str = "Temperature(C)";
const VRAM_USED: &str = "vramUsedBytes";
const VRAM_FREE: &str = "vramFreeBytes";

fn get(stats: &Props, key: &str) -> Option<f64> {
    stats.get(key).copied().filter(|v| v.is_finite())
}

/// Apple Silicon: GPU memory in use, MiB.
pub(super) fn apple_mem_used_mib(stats: &Props) -> Option<u32> {
    get(stats, APPLE_IN_USE_MEMORY).and_then(bytes_to_mib)
}

/// One Intel-Mac accelerator (integrated or discrete). `vram_total_mb`: the `VRAM,totalMB`
/// property of the accelerator's PCI device, if any (used when the driver reports no free VRAM).
pub(super) fn accelerator_sample(stats: &Props, vram_total_mb: Option<f64>) -> GpuSample {
    let usage = UTILISATION
        .iter()
        .find_map(|k| get(stats, k))
        .and_then(percent_to_permille);
    let used = get(stats, VRAM_USED).filter(|b| *b >= 0.0);
    let free = get(stats, VRAM_FREE).filter(|b| *b >= 0.0);
    let total = match (used, free) {
        (Some(u), Some(f)) => bytes_to_mib(u + f),
        _ => vram_total_mb
            .filter(|m| m.is_finite() && *m > 0.0 && *m <= u32::MAX as f64)
            .map(|m| m as u32),
    };
    GpuSample {
        usage_permille: usage,
        temp_decicelsius: get(stats, TEMPERATURE).and_then(celsius_to_deci),
        mem_used_mib: used.and_then(bytes_to_mib),
        mem_total_mib: total,
    }
}

/// Test helper: a recorded dictionary in its JSON form → [`Props`] (numbers only, like `macos_sys`).
#[cfg(test)]
pub(super) fn props_from_json(json: &str) -> Props {
    let v: serde_json::Value = serde_json::from_str(json).expect("fixture is JSON");
    v.as_object()
        .expect("fixture is an object")
        .iter()
        .filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: &str = include_str!("fixtures/m1max_perfstats_idle.json");
    const LOAD: &str = include_str!("fixtures/m1max_perfstats_load.json");

    #[test]
    fn apple_silicon_memory_from_recorded_samples() {
        let idle = props_from_json(IDLE);
        let load = props_from_json(LOAD);
        // 1379598336 and 2002911232 bytes.
        assert_eq!(apple_mem_used_mib(&idle), Some(1315));
        assert_eq!(apple_mem_used_mib(&load), Some(1910));
        // The Apple dictionary has none of the Intel-Mac VRAM keys: only utilisation is read
        // from it by the generic path (which `apple` does not use).
        let generic = accelerator_sample(&load, None);
        assert_eq!(generic.mem_used_mib, None);
        assert_eq!(generic.mem_total_mib, None);
        assert_eq!(generic.temp_decicelsius, None);
        assert_eq!(generic.usage_permille, Some(440));
    }

    /// AMD Radeon dictionary, reconstructed from public `ioreg` dumps (not recorded here).
    #[test]
    fn amd_discrete_gpu() {
        let stats = props_from_json(
            r#"{"Device Utilization %": 37, "GPU Activity(%)": 12, "Temperature(C)": 61,
                "Fan Speed(%)": 20, "Core Clock(MHz)": 1300, "Total Power(W)": 18,
                "vramUsedBytes": 1610612736, "vramFreeBytes": 2684354560}"#,
        );
        assert_eq!(
            accelerator_sample(&stats, Some(8192.0)),
            GpuSample {
                usage_permille: Some(370),
                temp_decicelsius: Some(610),
                mem_used_mib: Some(1536),
                mem_total_mib: Some(4096),
            }
        );
    }

    #[test]
    fn older_amd_key_and_vram_total_from_pci_device() {
        let stats = props_from_json(r#"{"GPU Activity(%)": 5, "vramUsedBytes": 268435456}"#);
        let s = accelerator_sample(&stats, Some(2048.0));
        assert_eq!(s.usage_permille, Some(50));
        assert_eq!(s.mem_used_mib, Some(256));
        assert_eq!(s.mem_total_mib, Some(2048));
        assert_eq!(s.temp_decicelsius, None);
    }

    /// Intel integrated GPU: utilisation only (shared memory, no VRAM keys).
    #[test]
    fn intel_integrated_gpu() {
        let stats = props_from_json(r#"{"Device Utilization %": 3, "recoveryCount": 0}"#);
        let s = accelerator_sample(&stats, None);
        assert_eq!(
            s,
            GpuSample {
                usage_permille: Some(30),
                ..GpuSample::default()
            }
        );
    }

    #[test]
    fn malformed_values_are_dropped() {
        let stats: Props = [
            ("Device Utilization %", f64::NAN),
            ("GPU Activity(%)", 250.0),
            ("Temperature(C)", -1.0),
            ("vramUsedBytes", -5.0),
            ("vramFreeBytes", 1e300),
            (APPLE_IN_USE_MEMORY, f64::INFINITY),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        // NaN is skipped, so the next utilisation key is used (clamped to 100 %).
        let s = accelerator_sample(&stats, Some(f64::NAN));
        assert_eq!(
            s,
            GpuSample {
                usage_permille: Some(1000),
                ..GpuSample::default()
            }
        );
        assert_eq!(apple_mem_used_mib(&stats), None);
        assert_eq!(accelerator_sample(&Props::new(), Some(-1.0)), GpuSample::default());
        assert_eq!(apple_mem_used_mib(&Props::new()), None);
    }
}
