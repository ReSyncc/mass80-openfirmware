//! Apple Silicon GPU: utilisation from IOReport power-state residency (`residency`), memory in use
//! from the `AGXAccelerator` `PerformanceStatistics` (`perfstats`), total = physical RAM (unified
//! memory: the GPU allocates from the same pool as the CPU). No temperature (see the `gpu` module
//! docs). Also used by an x86_64 build running under Rosetta 2 on Apple Silicon.

use sysinfo::{MemoryRefreshKind, RefreshKind, System};

use super::macos_sys::{Accelerator, GpuResidency};
use super::residency::{active_permille, Residencies};
use super::{bytes_to_mib, perfstats, GpuSample, GpuSource};

/// IOKit class of Apple's GPU driver (`AGXAcceleratorG13X` on M1 Pro/Max, `AGXAcceleratorG14G`, ...).
pub(super) fn is_apple_gpu(class: &str) -> bool {
    class.starts_with("AGXAccelerator")
}

/// The Apple Silicon source.
#[derive(Debug)]
pub(super) struct AppleGpu {
    accel: Accelerator,
    residency: Option<GpuResidency>,
    prev: Option<Residencies>,
    ram_mib: Option<u32>,
}

impl AppleGpu {
    /// Takes the Apple GPU out of `accels`; `None` if there is none.
    pub(super) fn open(accels: Vec<Accelerator>) -> Option<AppleGpu> {
        let accel = accels.into_iter().find(|a| is_apple_gpu(a.class()))?;
        let residency = GpuResidency::open();
        if residency.is_none() {
            tracing::info!("IOReport GPU residency unavailable: GPU utilisation will be absent");
        }
        let sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        let ram_mib = bytes_to_mib(sys.total_memory() as f64).filter(|m| *m > 0);
        Some(AppleGpu {
            accel,
            residency,
            prev: None,
            ram_mib,
        })
    }
}

impl GpuSource for AppleGpu {
    fn sample(&mut self) -> Option<GpuSample> {
        let cur = self.residency.as_mut().and_then(GpuResidency::sample);
        let usage = match (&self.prev, &cur) {
            (Some(p), Some(c)) => active_permille(p, c),
            _ => None,
        };
        self.prev = cur;
        let used = self
            .accel
            .perf_stats()
            .and_then(|p| perfstats::apple_mem_used_mib(&p));
        GpuSample {
            usage_permille: usage,
            temp_decicelsius: None,
            mem_used_mib: used,
            mem_total_mib: used.and(self.ram_mib),
        }
        .sanitized()
    }

    fn name(&self) -> &'static str {
        if self.residency.is_some() {
            "apple-ioreport"
        } else {
            "apple-iokit"
        }
    }

    fn reset(&mut self) {
        self.prev = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_gpu_classes() {
        assert!(is_apple_gpu("AGXAcceleratorG13X"));
        assert!(is_apple_gpu("AGXAcceleratorG14G"));
        assert!(!is_apple_gpu("AMDRadeonX6000_AMDNavi14GraphicsAccelerator"));
        assert!(!is_apple_gpu("IntelAccelerator"));
        assert!(!is_apple_gpu(""));
    }

    /// On Apple Silicon: the second sample has utilisation, memory and the RAM total.
    #[test]
    fn live_apple_gpu_if_present() {
        let Some(mut g) = AppleGpu::open(Accelerator::all()) else {
            return;
        };
        let first = g.sample();
        assert!(first.is_none_or(|s| s.usage_permille.is_none()), "{first:?}");
        std::thread::sleep(std::time::Duration::from_millis(50));
        let s = g.sample().expect("reading");
        if g.residency.is_some() {
            assert!(s.usage_permille.is_some(), "{s:?}");
        }
        assert!(s.mem_used_mib.is_some() && s.mem_total_mib.is_some(), "{s:?}");
        g.reset();
        assert!(g.sample().is_none_or(|s| s.usage_permille.is_none()));
    }
}
