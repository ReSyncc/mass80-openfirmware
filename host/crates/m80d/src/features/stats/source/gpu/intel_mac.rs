//! Intel Macs (integrated Intel, discrete AMD/NVIDIA, eGPUs): every `IOAccelerator`'s
//! `PerformanceStatistics` (`perfstats::accelerator_sample`), busiest adapter reported. The
//! accelerator list is re-enumerated every [`RESCAN`] (eGPU hot-plug, GPU switching).
//!
//! Compiled for `x86_64-apple-darwin` and `aarch64-apple-darwin`; not run on Intel hardware
//! (development machine is Apple Silicon), and the key names are from public `ioreg` dumps.

use std::time::{Duration, Instant};

use super::macos_sys::Accelerator;
use super::{busiest, perfstats, GpuSample, GpuSource};

const RESCAN: Duration = Duration::from_secs(60);

/// The IOAccelerator source.
#[derive(Debug)]
pub(super) struct IoAccelGpu {
    /// Accelerators with their `VRAM,totalMB` (read once per scan).
    accels: Vec<(Accelerator, Option<f64>)>,
    scanned: Instant,
}

impl IoAccelGpu {
    /// `None` if no accelerator reports `PerformanceStatistics`.
    pub(super) fn open(accels: Vec<Accelerator>) -> Option<IoAccelGpu> {
        let accels = with_vram(accels);
        accels
            .iter()
            .any(|(a, _)| a.perf_stats().is_some())
            .then(|| IoAccelGpu {
                accels,
                scanned: Instant::now(),
            })
    }
}

fn with_vram(accels: Vec<Accelerator>) -> Vec<(Accelerator, Option<f64>)> {
    accels
        .into_iter()
        .map(|a| {
            let v = a.vram_total_mb();
            (a, v)
        })
        .collect()
}

impl GpuSource for IoAccelGpu {
    fn sample(&mut self) -> Option<GpuSample> {
        if self.scanned.elapsed() >= RESCAN {
            self.accels = with_vram(Accelerator::all());
            self.scanned = Instant::now();
        }
        busiest(self.accels.iter().filter_map(|(a, vram)| {
            a.perf_stats()
                .map(|p| perfstats::accelerator_sample(&p, *vram))
        }))
        .and_then(GpuSample::sanitized)
    }

    fn name(&self) -> &'static str {
        "iokit-accelerator"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the Intel-Mac path against whatever accelerators this Mac has (on Apple Silicon: the
    /// AGX one, whose dictionary only yields utilisation). Must not panic.
    #[test]
    fn generic_path_on_this_mac() {
        if let Some(mut g) = IoAccelGpu::open(Accelerator::all()) {
            if let Some(t) = Instant::now().checked_sub(RESCAN) {
                g.scanned = t; // forces a rescan on the next sample
            }
            if let Some(s) = g.sample() {
                assert_eq!(s.sanitized(), Some(s));
            }
        }
    }
}
