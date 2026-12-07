//! Windows GPU source: D3DKMT utilisation and dedicated memory per adapter (`d3dkmt`), NVML
//! temperature for NVIDIA adapters, busiest adapter reported. The adapter list is re-enumerated
//! every [`RESCAN`] (driver updates, eGPUs).
//!
//! Compile-checked for `x86_64-pc-windows-msvc` (type check + clippy); not run on Windows yet.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::d3dkmt::{dedicated_mib, nvml_celsius, usage_permille};
use super::windows_sys::{adapters, Adapter, Nvml};
use super::{busiest, celsius_to_deci, GpuSample, GpuSource};

const RESCAN: Duration = Duration::from_secs(60);
const NVIDIA: u32 = 0x10DE;

/// The Windows source.
#[derive(Debug)]
pub(super) struct WindowsGpu {
    adapters: Vec<Adapter>,
    /// Previous node running times per adapter LUID, and when they were taken.
    prev: HashMap<u64, (Instant, Vec<Option<i64>>)>,
    nvml: Option<Nvml>,
    nvml_tried: bool,
    scanned: Instant,
}

impl WindowsGpu {
    /// `None` if there is no hardware adapter.
    pub(super) fn open() -> Option<WindowsGpu> {
        let adapters = adapters();
        if adapters.is_empty() {
            return None;
        }
        let mut g = WindowsGpu {
            adapters,
            prev: HashMap::new(),
            nvml: None,
            nvml_tried: false,
            scanned: Instant::now(),
        };
        g.load_nvml();
        Some(g)
    }

    /// NVML is only loaded when an NVIDIA adapter is present (once).
    fn load_nvml(&mut self) {
        if !self.nvml_tried && self.adapters.iter().any(|a| a.vendor_id == Some(NVIDIA)) {
            self.nvml_tried = true;
            self.nvml = Nvml::load();
            if self.nvml.is_none() {
                tracing::info!("NVML unavailable: no NVIDIA GPU temperature");
            }
        }
    }
}

impl GpuSource for WindowsGpu {
    fn sample(&mut self) -> Option<GpuSample> {
        if self.scanned.elapsed() >= RESCAN {
            let fresh = adapters();
            if !fresh.is_empty() {
                self.adapters = fresh;
                self.prev
                    .retain(|luid, _| self.adapters.iter().any(|a| a.luid() == *luid));
                self.load_nvml();
            }
            self.scanned = Instant::now();
        }
        let temps = self
            .nvml
            .as_ref()
            .map(Nvml::temperatures)
            .unwrap_or_default();
        let now = Instant::now();
        let mut readings = Vec::with_capacity(self.adapters.len());
        for a in &self.adapters {
            let running = a.node_running_times();
            let usage = self.prev.get(&a.luid()).and_then(|(at, before)| {
                let elapsed = now.duration_since(*at).as_nanos() / 100;
                usage_permille(before, &running, u64::try_from(elapsed).ok()?)
            });
            self.prev.insert(a.luid(), (now, running));
            let (used, total) = dedicated_mib(&a.segments());
            let temp = (a.vendor_id == Some(NVIDIA))
                .then(|| nvml_celsius(a.pci, &temps))
                .flatten()
                .and_then(|c| celsius_to_deci(f64::from(c)));
            readings.push(GpuSample {
                usage_permille: usage,
                temp_decicelsius: temp,
                mem_used_mib: used,
                mem_total_mib: total,
            });
        }
        busiest(readings).and_then(GpuSample::sanitized)
    }

    fn name(&self) -> &'static str {
        if self.nvml.is_some() {
            "windows-d3dkmt-nvml"
        } else {
            "windows-d3dkmt"
        }
    }

    fn reset(&mut self) {
        self.prev.clear();
    }
}
