//! GPU statistics behind [`GpuSource`]: the `gpu`, `gpu_temp`, `gpu_mem_used` and `gpu_mem_total`
//! STATS keys (percent ×10, °C ×10, MiB, MiB).
//!
//! [`default_source`] picks an implementation at run time and falls back to [`NullGpu`] (keys
//! omitted) whenever the platform interface is missing or fails; a source that fails later just
//! returns `None` or leaves single fields empty. Nothing here spawns processes or needs privileges.
//!
//! | platform | source | utilisation | memory | temperature |
//! |---|---|---|---|---|
//! | macOS, Apple Silicon | `apple` | IOReport `GPU Stats` / `GPU Performance States` (`GPUPH`): share of time the GPU was not `OFF` between two samples ("GPU HW active residency", as `powermetrics` reports it) | IOKit `AGXAccelerator` `PerformanceStatistics` → `In use system memory`; total = physical RAM (unified memory) | none found on the M1 Max used for development — see below |
//! | macOS, Intel | `intel_mac` | IOKit `IOAccelerator` `PerformanceStatistics` → `Device Utilization %` (or `GPU Activity(%)`) | `vramUsedBytes` (+ `vramFreeBytes`, or the `VRAM,totalMB` property of the PCI device) | `Temperature(C)` where the driver reports it (AMD) |
//! | Windows | `windows_gpu` | D3DKMT node running times (`D3DKMTQueryStatistics`): busiest engine of the adapter, as Task Manager shows it | D3DKMT segment statistics: dedicated (non-aperture) segments, resident bytes / commit limit | NVML (`nvml.dll`, loaded at run time) for NVIDIA adapters |
//! | Linux, others | [`NullGpu`] | — | — | — |
//!
//! Apple Silicon note: the `Device Utilization %` that IOKit also reports there does not follow
//! compute work (it stayed near 0 % with a Metal compute kernel saturating the GPU of the M1 Max
//! used for development, while IOReport showed 99.9 % active), hence IOReport.
//!
//! Temperature also comes from the temperature sensors `SysinfoSource` already reads for
//! `cpu_temp`: a sensor whose label contains "gpu" (e.g. the SMC `TG0P` sensor sysinfo exposes as
//! "GPU" on Intel Macs) fills `gpu_temp` when the GPU source has none. Apple Silicon's HID sensors
//! carry no GPU label (`PMU tdie*`, `PMU tdev*`, `PMU TP*` on the M1 Max), and IOReport's
//! `GPU Stats` / `Temperature` channels read 0 there, so `gpu_temp` stays absent rather than guessed.
//!
//! **Multi-GPU:** the busiest adapter is reported (highest utilisation, then most memory in use,
//! then enumeration order), and all four keys come from that one adapter so they stay consistent.
//! A stats display answers "how loaded is the GPU that is working"; an idle integrated GPU next to a
//! busy discrete one (or the reverse) would otherwise hide the load.
//!
//! **Threading and cost:** sources make blocking OS calls, so `SysinfoSource` constructs and samples
//! them on its background sensor thread, never on the async runtime (see `super::Sensors`). Measured
//! on an M1 Max (release build): one Apple Silicon sample costs ≈0.19 ms CPU in a tight loop
//! (IOReport ≈0.17 ms, the IOKit property ≈0.03 ms) but ≈0.7 ms at 1 Hz with cold caches. Whole
//! `m80d` linked to `m80-sim` at 1 s STATS, temperatures on, 2 × 300 s on a fully loaded machine:
//! 0.245–0.252 % → 0.325–0.328 % of one core (+≈0.08 %), RSS 7.8 → 9.1 MB (IOReport and the
//! persistent sensor thread).
//!
//! `unsafe` FFI is confined to one module per platform (`macos_sys`, `windows_sys`) behind safe
//! wrappers; the parsing and normalisation of what they return (`perfstats`, `residency`, `d3dkmt`)
//! is plain code, compiled and unit-tested on every platform with recorded samples (`gpu/fixtures/`).
//!
//! Not implemented: Linux (NVIDIA via NVML; AMD via `/sys/class/drm/card*/device/gpu_busy_percent`,
//! `mem_info_vram_used`, hwmon `temp1_input`; Intel needs perf privileges), AMD temperature on
//! Windows (ADLX).

#[cfg(any(windows, test))]
mod d3dkmt;
#[cfg(any(target_os = "macos", test))]
mod perfstats;
#[cfg(any(target_os = "macos", test))]
mod residency;

#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
mod intel_mac;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos_sys;

#[cfg(windows)]
mod windows_gpu;
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_sys;

/// One GPU reading in device-protocol units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuSample {
    /// Utilisation, percent ×10.
    pub usage_permille: Option<u32>,
    /// Temperature, °C ×10.
    pub temp_decicelsius: Option<i32>,
    /// Memory in use, MiB.
    pub mem_used_mib: Option<u32>,
    /// Memory total, MiB.
    pub mem_total_mib: Option<u32>,
}

impl GpuSample {
    /// True if no field is set.
    pub fn is_empty(&self) -> bool {
        *self == GpuSample::default()
    }

    /// Drops out-of-range values (a last line of defence against malformed OS data) and returns
    /// `None` if nothing is left.
    pub fn sanitized(self) -> Option<GpuSample> {
        let s = GpuSample {
            usage_permille: self.usage_permille.filter(|u| *u <= 1000),
            temp_decicelsius: self.temp_decicelsius.filter(|t| (1..1500).contains(t)),
            mem_used_mib: self.mem_used_mib,
            mem_total_mib: self.mem_total_mib.filter(|t| *t > 0),
        };
        (!s.is_empty()).then_some(s)
    }
}

/// A GPU statistics provider. Implementations may block briefly in OS calls; `SysinfoSource` only
/// calls them from its background sensor thread.
pub trait GpuSource: Send {
    /// Takes a reading; `None` if unavailable. Rate-based values (utilisation) cover the time since
    /// the previous call, so the first call after construction or [`GpuSource::reset`] may only
    /// carry memory.
    fn sample(&mut self) -> Option<GpuSample>;
    /// Implementation name (for logs).
    fn name(&self) -> &'static str;
    /// Forgets rate baselines (the stream restarted after a pause).
    fn reset(&mut self) {}
}

/// Always `None`.
#[derive(Debug, Default)]
pub struct NullGpu;

impl GpuSource for NullGpu {
    fn sample(&mut self) -> Option<GpuSample> {
        None
    }

    fn name(&self) -> &'static str {
        "none"
    }
}

/// The GPU source for this platform, or [`NullGpu`] if none works here. May block for a few
/// milliseconds (device enumeration): call it off the async runtime.
pub fn default_source() -> Box<dyn GpuSource> {
    platform_source().unwrap_or_else(|| Box::new(NullGpu))
}

#[cfg(target_os = "macos")]
fn platform_source() -> Option<Box<dyn GpuSource>> {
    let accels = macos_sys::Accelerator::all();
    if accels.iter().any(|a| apple::is_apple_gpu(a.class())) {
        return apple::AppleGpu::open(accels).map(|g| Box::new(g) as Box<dyn GpuSource>);
    }
    intel_mac::IoAccelGpu::open(accels).map(|g| Box::new(g) as Box<dyn GpuSource>)
}

#[cfg(windows)]
fn platform_source() -> Option<Box<dyn GpuSource>> {
    windows_gpu::WindowsGpu::open().map(|g| Box::new(g) as Box<dyn GpuSource>)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn platform_source() -> Option<Box<dyn GpuSource>> {
    None
}

const MIB: f64 = 1024.0 * 1024.0;

/// Bytes → MiB (rounded down); `None` for negative, non-finite or absurd values.
#[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
fn bytes_to_mib(bytes: f64) -> Option<u32> {
    (bytes.is_finite() && bytes >= 0.0)
        .then(|| bytes / MIB)
        .filter(|m| *m <= u32::MAX as f64)
        .map(|m| m as u32)
}

/// Percent → percent ×10; `None` for non-finite or negative values, clamped to 100 %.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn percent_to_permille(pct: f64) -> Option<u32> {
    (pct.is_finite() && pct >= 0.0).then(|| (pct.min(100.0) * 10.0).round() as u32)
}

/// °C → °C ×10; `None` outside (0, 150) °C (sensor errors read as 0, -1, 255, ...).
#[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
fn celsius_to_deci(c: f64) -> Option<i32> {
    (c.is_finite() && c > 0.0 && c < 150.0).then(|| (c * 10.0).round() as i32)
}

/// The busiest adapter's reading: highest utilisation, then most memory in use, then the first
/// one (enumeration order). Empty readings are ignored.
#[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
fn busiest(readings: impl IntoIterator<Item = GpuSample>) -> Option<GpuSample> {
    let key = |s: &GpuSample| (s.usage_permille, s.mem_used_mib);
    readings
        .into_iter()
        .filter(|s| !s.is_empty())
        .fold(None, |best: Option<GpuSample>, s| match best {
            Some(b) if key(&b) >= key(&s) => Some(b),
            _ => Some(s),
        })
}

/// Fixtures (`gpu/fixtures/`), recorded on the development machine (Apple M1 Max, 32-core GPU,
/// `AGXAcceleratorG13X`, macOS 27) unless noted. "load" = a throwaway Swift/Metal one-off running
/// a compute kernel that saturates the GPU; "idle" = no load of our own (display composition and
/// other processes still use the GPU).
///
/// * `m1max_perfstats_{idle,load}.plist`: `ioreg -a -r -c IOAccelerator -d 1`, then
///   `plutil -extract 0.PerformanceStatistics xml1`; `.json`: the same with `plutil … json` (for
///   the tests that run on every platform; the macOS tests check both convert identically).
/// * `m1max_ioreport_{idle,load}.json`: two cumulative IOReport `GPU Stats` /
///   `GPU Performance States` samples 1 s apart (state, residency in 24 MHz ticks), printed by a
///   small C program around `IOReportCreateSamples`. Active residency 41.6 % idle, 99.9 % loaded,
///   while `PerformanceStatistics` → `Device Utilization %` read 94 % "idle" and 44 % loaded.
/// * `malformed_perfstats.plist`: hand-written, every non-number value type a driver could return.
///
/// Intel-Mac and Windows samples are synthetic (inline in their tests): no such machine was
/// available to record them.
#[cfg(test)]
mod tests {
    use super::*;

    fn s(usage: Option<u32>, used: Option<u32>) -> GpuSample {
        GpuSample {
            usage_permille: usage,
            mem_used_mib: used,
            ..GpuSample::default()
        }
    }

    #[test]
    fn null_gpu_is_none() {
        let mut g = NullGpu;
        assert_eq!(g.sample(), None);
        assert_eq!(g.name(), "none");
        g.reset();
        assert_eq!(g.sample(), None);
    }

    /// Whatever the platform offers, the default source never panics and only yields sane values
    /// (on platforms without an implementation this is the absent path).
    #[test]
    fn default_source_degrades_gracefully() {
        let mut g = default_source();
        for _ in 0..2 {
            if let Some(s) = g.sample() {
                assert_eq!(s.sanitized(), Some(s), "{} {s:?}", g.name());
            }
        }
        g.reset();
        let _ = g.sample();
    }

    #[test]
    fn units() {
        assert_eq!(bytes_to_mib(1_985_888_256.0), Some(1893));
        assert_eq!(bytes_to_mib(0.0), Some(0));
        assert_eq!(bytes_to_mib(-1.0), None);
        assert_eq!(bytes_to_mib(f64::NAN), None);
        assert_eq!(bytes_to_mib(f64::INFINITY), None);
        assert_eq!(bytes_to_mib(1e30), None);
        assert_eq!(percent_to_permille(47.0), Some(470));
        assert_eq!(percent_to_permille(12.34), Some(123));
        assert_eq!(percent_to_permille(250.0), Some(1000));
        assert_eq!(percent_to_permille(-3.0), None);
        assert_eq!(percent_to_permille(f64::NAN), None);
        assert_eq!(celsius_to_deci(41.26), Some(413));
        assert_eq!(celsius_to_deci(0.0), None);
        assert_eq!(celsius_to_deci(255.0), None);
        assert_eq!(celsius_to_deci(f64::NAN), None);
    }

    #[test]
    fn sanitized_drops_bad_fields() {
        let bad = GpuSample {
            usage_permille: Some(1001),
            temp_decicelsius: Some(-10),
            mem_used_mib: Some(5),
            mem_total_mib: Some(0),
        };
        assert_eq!(bad.sanitized(), Some(s(None, Some(5))));
        assert_eq!(GpuSample::default().sanitized(), None);
        let good = GpuSample {
            usage_permille: Some(1000),
            temp_decicelsius: Some(655),
            mem_used_mib: Some(0),
            mem_total_mib: Some(8192),
        };
        assert_eq!(good.sanitized(), Some(good));
    }

    #[test]
    fn busiest_adapter_wins() {
        let idle_igpu = s(Some(0), Some(300));
        let busy_dgpu = s(Some(870), Some(2048));
        assert_eq!(busiest([idle_igpu, busy_dgpu]), Some(busy_dgpu));
        assert_eq!(busiest([busy_dgpu, idle_igpu]), Some(busy_dgpu));
        // Equal utilisation: more memory in use; then the first one.
        let a = s(Some(0), Some(100));
        let b = s(Some(0), Some(900));
        assert_eq!(busiest([a, b]), Some(b));
        let c = s(Some(0), Some(100));
        let first = GpuSample {
            mem_total_mib: Some(1),
            ..c
        };
        assert_eq!(busiest([first, c]), Some(first));
        // A known utilisation beats an unknown one; empty readings are skipped.
        assert_eq!(
            busiest([s(None, Some(4000)), s(Some(1), None)]),
            Some(s(Some(1), None))
        );
        assert_eq!(busiest([GpuSample::default()]), None);
        assert_eq!(busiest(Vec::new()), None);
    }

    /// Live check against this machine's GPU; skipped unless `M80_LIVE_GPU=1`
    /// (`M80_LIVE_GPU=1 cargo test -p m80d live_gpu -- --nocapture`).
    #[test]
    fn live_gpu_smoke() {
        if std::env::var("M80_LIVE_GPU").as_deref() != Ok("1") {
            eprintln!("live_gpu_smoke skipped (set M80_LIVE_GPU=1)");
            return;
        }
        let t0 = std::time::Instant::now();
        let mut g = default_source();
        eprintln!("GPU source: {} (opened in {:?})", g.name(), t0.elapsed());
        assert_ne!(g.name(), "none", "no GPU source on this machine");
        let first = g.sample();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let t1 = std::time::Instant::now();
        let second = g.sample();
        eprintln!(
            "first  {first:?}\nsecond {second:?} (sampled in {:?})",
            t1.elapsed()
        );
        let s = second.expect("no GPU reading");
        assert_eq!(s.sanitized(), Some(s));
        assert!(s.usage_permille.is_some(), "no utilisation");
        assert!(s.mem_used_mib.is_some(), "no memory in use");
        if let (Some(u), Some(t)) = (s.mem_used_mib, s.mem_total_mib) {
            assert!(u <= t, "{u} > {t} MiB");
        }
    }
}
