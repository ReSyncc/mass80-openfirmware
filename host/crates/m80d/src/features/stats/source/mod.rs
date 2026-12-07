//! System statistics behind the [`StatsSource`] trait.
//!
//! * [`SysinfoSource`] — real values via `sysinfo`: CPU total + per-core, frequency, memory,
//!   network rates, CPU temperature where the OS exposes it, GPU via a [`gpu::GpuSource`].
//! * [`SyntheticSource`] — deterministic fake values (tests, UI development without load).
//!
//! The service only samples while linked and only at the device-requested cadence. Expensive
//! readings are cached: temperatures refresh every 10 s, CPU frequency every 10 s, and keys the
//! device did not ask for (SUBSCRIBE `keys`) are not collected at all. Blocking OS calls
//! (temperature sensors, the GPU source) run on a background thread (`Sensors`); a sample uses
//! the latest values they produced and never waits for them.
//!
//! Measured cost on an Apple Silicon Mac (28 network interfaces): one full sample ≈ 2 ms CPU,
//! dominated by the network counters (`sysctl` per interface, in the kernel); the GPU adds
//! ≈0.2–0.7 ms on the sensor thread (see [`gpu`]).

pub mod gpu;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use m80_proto::chan::system::Stats;
use sysinfo::{Components, Networks, System};

use gpu::{GpuSample, GpuSource};

/// The STATS keys a [`GpuSource`] fills.
const GPU_KEYS: &[&str] = &["gpu", "gpu_temp", "gpu_mem_used", "gpu_mem_total"];

/// Which STATS keys the device wants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyFilter(Option<Vec<String>>);

impl KeyFilter {
    /// Every key.
    pub fn all() -> Self {
        KeyFilter(None)
    }

    /// Only these keys.
    pub fn only(keys: Vec<String>) -> Self {
        KeyFilter(Some(keys))
    }

    /// From a SUBSCRIBE `keys` field.
    pub fn from_option(keys: Option<Vec<String>>) -> Self {
        KeyFilter(keys)
    }

    /// The explicit key list, if any.
    pub fn keys(&self) -> Option<&[String]> {
        self.0.as_deref()
    }

    /// True if `key` should be collected.
    pub fn wants(&self, key: &str) -> bool {
        self.0.as_ref().is_none_or(|k| k.iter().any(|x| x == key))
    }

    /// True if any of `keys` should be collected.
    pub fn wants_any(&self, keys: &[&str]) -> bool {
        keys.iter().any(|k| self.wants(k))
    }

    /// Drops unwanted keys from `s`.
    pub fn apply(&self, s: &mut Stats) {
        if let Some(k) = &self.0 {
            s.retain_keys(k);
        }
    }
}

/// A source of system statistics.
pub trait StatsSource: Send {
    /// Called when a new device session starts or the stream (re)starts; primes rate counters.
    fn reset(&mut self) {}
    /// Takes a sample. Implementations may skip keys `want` does not include.
    fn sample(&mut self, want: &KeyFilter) -> Stats;
}

/// Unix time in ms.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Temperatures change slowly and reading them is costly on macOS (≈5 ms CPU and ≈80 ms of
/// blocking IOKit HID calls on Apple Silicon), so they are read on the sensor thread at most this
/// often; samples use the latest value.
const TEMP_REFRESH: Duration = Duration::from_secs(10);
/// The interface list itself is re-enumerated this often (counters are read every sample).
const NET_LIST_REFRESH: Duration = Duration::from_secs(60);
const FREQ_REFRESH: Duration = Duration::from_secs(10);
const MIB: u64 = 1024 * 1024;

/// Interfaces excluded from network totals: loopback and common virtual/tunnel interfaces whose
/// traffic is also counted on a physical interface.
fn is_virtual_interface(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "lo",
        "utun",
        "awdl",
        "llw",
        "gif",
        "stf",
        "bridge",
        "vmnet",
        "veth",
        "docker",
        "br-",
        "virbr",
        "anpi",
        "ap1",
        "tailscale",
        "wg",
        "zt",
    ];
    let n = name.to_ascii_lowercase();
    PREFIXES.iter().any(|p| n.starts_with(p)) || n.contains("loopback")
}

/// Does a sensor label look like a CPU temperature?
fn is_cpu_sensor(label: &str) -> bool {
    const HINTS: &[&str] = &[
        "cpu", "package", "tctl", "tdie", "core", "pacc", "eacc", "k10temp", "coretemp", "soc",
    ];
    let l = label.to_ascii_lowercase();
    HINTS.iter().any(|h| l.contains(h)) && !l.contains("battery")
}

/// Does a sensor label name a GPU sensor? (Only explicit labels: e.g. "GPU" — SMC `TG0P` on Intel
/// Macs — or Linux's "amdgpu edge"; Apple Silicon's HID sensors have none.)
fn is_gpu_sensor(label: &str) -> bool {
    label.to_ascii_lowercase().contains("gpu")
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hottest sensor whose label passes `filter`, °C ×10.
fn hottest(comps: &Components, filter: fn(&str) -> bool) -> Option<i32> {
    comps
        .list()
        .iter()
        .filter(|c| filter(c.label()))
        .filter_map(|c| c.temperature())
        .filter(|t| t.is_finite() && *t > 0.0 && *t < 150.0)
        .fold(None, |m: Option<f32>, t| Some(m.map_or(t, |m| m.max(t))))
        .map(|t| (t * 10.0).round() as i32)
}

/// Builds the GPU source on the sensor thread (device enumeration blocks).
type GpuFactory = Box<dyn FnOnce() -> Box<dyn GpuSource> + Send>;

/// Work for the sensor thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    /// Refresh temperature sensors.
    Temps = 0,
    /// Take a GPU reading.
    Gpu = 1,
    /// Forget the GPU's rate baselines, then take a reading (stream restart).
    GpuReset = 2,
}

/// What the sensor thread produced last.
#[derive(Debug, Default)]
struct Readings {
    cpu_temp: Option<i32>,
    /// Hottest sensor labelled as a GPU sensor ([`is_gpu_sensor`]).
    gpu_sensor_temp: Option<i32>,
    /// Latest GPU reading and when it was taken.
    gpu: Option<(Instant, Option<GpuSample>)>,
    /// Name of the GPU source, once built.
    gpu_source: Option<&'static str>,
}

#[derive(Default)]
struct Shared {
    readings: Mutex<Readings>,
    /// Per [`Job`]: queued and not started yet.
    pending: [AtomicBool; 3],
    /// Taken by the thread when it first needs the GPU source; `None` = [`gpu::default_source`].
    gpu_factory: Mutex<Option<GpuFactory>>,
}

/// Blocking sensor reads — temperature sensors (at most every [`TEMP_REFRESH`]) and the GPU source
/// (once per sample, only while GPU keys are wanted) — run on one background thread,
/// `m80d-sensors`, started on first use and ended when the source is dropped. Callers take the
/// latest values and never wait; a job already queued is not queued again, so a slow or hung OS
/// call cannot build a backlog. A panic in a read disables that read (values become absent).
struct Sensors {
    shared: Arc<Shared>,
    tx: Option<mpsc::SyncSender<Job>>,
}

impl Sensors {
    fn new(gpu_factory: Option<GpuFactory>) -> Self {
        let shared = Shared {
            gpu_factory: Mutex::new(gpu_factory),
            ..Shared::default()
        };
        Sensors {
            shared: Arc::new(shared),
            tx: None,
        }
    }

    /// Queues `job` unless it is already pending; starts the thread on first use.
    fn request(&mut self, job: Job) {
        let flag = &self.shared.pending[job as usize];
        if flag.swap(true, Ordering::AcqRel) {
            return;
        }
        if self.tx.is_none() {
            let (tx, rx) = mpsc::sync_channel(3);
            let shared = self.shared.clone();
            match std::thread::Builder::new()
                .name("m80d-sensors".into())
                .stack_size(256 * 1024)
                .spawn(move || sensor_thread(&rx, &shared))
            {
                Ok(_) => self.tx = Some(tx),
                Err(e) => tracing::warn!(error = %e, "cannot start the sensor thread"),
            }
        }
        let sent = self.tx.as_ref().is_some_and(|tx| tx.try_send(job).is_ok());
        if !sent {
            flag.store(false, Ordering::Release);
        }
    }

    fn readings(&self) -> std::sync::MutexGuard<'_, Readings> {
        lock(&self.shared.readings)
    }
}

fn sensor_thread(rx: &mpsc::Receiver<Job>, shared: &Shared) {
    let mut comps: Option<Components> = None;
    let mut temps_broken = false;
    let mut gpu: Option<Box<dyn GpuSource>> = None;
    while let Ok(job) = rx.recv() {
        shared.pending[job as usize].store(false, Ordering::Release);
        match job {
            Job::Temps if temps_broken => {}
            Job::Temps => {
                let read = catch_unwind(AssertUnwindSafe(|| {
                    let c = comps.get_or_insert_with(Components::new_with_refreshed_list);
                    c.refresh(false);
                    (hottest(c, is_cpu_sensor), hottest(c, is_gpu_sensor))
                }));
                let (cpu, gpu_t) = read.unwrap_or_else(|_| {
                    tracing::error!("temperature sensor read panicked; temperatures disabled");
                    temps_broken = true;
                    comps = None;
                    (None, None)
                });
                let mut r = lock(&shared.readings);
                r.cpu_temp = cpu;
                r.gpu_sensor_temp = gpu_t;
            }
            Job::Gpu | Job::GpuReset => {
                let read = catch_unwind(AssertUnwindSafe(|| {
                    let g = gpu.get_or_insert_with(|| {
                        let factory = lock(&shared.gpu_factory).take();
                        let g = factory.map_or_else(gpu::default_source, |f| f());
                        tracing::info!(source = g.name(), "GPU statistics source");
                        g
                    });
                    if job == Job::GpuReset {
                        g.reset();
                    }
                    (g.sample().and_then(GpuSample::sanitized), g.name())
                }));
                let (sample, name) = read.unwrap_or_else(|_| {
                    tracing::error!("GPU read panicked; GPU statistics disabled");
                    gpu = Some(Box::new(gpu::NullGpu));
                    (None, "none")
                });
                let mut r = lock(&shared.readings);
                r.gpu = Some((Instant::now(), sample));
                r.gpu_source = Some(name);
            }
        }
    }
}

/// Real statistics via `sysinfo`.
pub struct SysinfoSource {
    sys: System,
    networks: Option<Networks>,
    net_list_at: Option<Instant>,
    sensors: Sensors,
    temperatures: bool,
    last_net: Option<Instant>,
    temp_kick: Option<Instant>,
    /// When the last GPU reading was requested (`None`: GPU keys not wanted yet).
    gpu_kick: Option<Instant>,
    freq_cache: Option<(Instant, Option<u32>)>,
}

impl std::fmt::Debug for SysinfoSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SysinfoSource")
            .field("temperatures", &self.temperatures)
            .field("gpu", &self.sensors.readings().gpu_source)
            .finish()
    }
}

impl SysinfoSource {
    /// Creates the source; `temperatures` enables sensor reads. The GPU source
    /// ([`gpu::default_source`]) is built on the sensor thread when GPU keys are first wanted.
    pub fn new(temperatures: bool) -> Self {
        Self::build(temperatures, None)
    }

    /// Like [`SysinfoSource::new`] with a given GPU source (tests, other GPU backends).
    pub fn with_gpu(temperatures: bool, gpu: Box<dyn GpuSource>) -> Self {
        Self::build(temperatures, Some(Box::new(move || gpu)))
    }

    fn build(temperatures: bool, gpu: Option<GpuFactory>) -> Self {
        SysinfoSource {
            sys: System::new(),
            networks: None,
            net_list_at: None,
            sensors: Sensors::new(gpu),
            temperatures,
            last_net: None,
            temp_kick: None,
            gpu_kick: None,
            freq_cache: None,
        }
    }

    /// Latest (CPU, GPU-sensor) temperatures; requests a refresh when due.
    fn temps(&mut self) -> (Option<i32>, Option<i32>) {
        if !self.temperatures {
            return (None, None);
        }
        if self.temp_kick.is_none_or(|t| t.elapsed() >= TEMP_REFRESH) {
            self.temp_kick = Some(Instant::now());
            self.sensors.request(Job::Temps);
        }
        let r = self.sensors.readings();
        (r.cpu_temp, r.gpu_sensor_temp)
    }

    /// The GPU reading requested by the previous sample, if the sensor thread has delivered it
    /// (so a stuck OS call yields "absent", never stale values); requests the next one.
    fn gpu(&mut self) -> Option<GpuSample> {
        let asked = self.gpu_kick.replace(Instant::now());
        let latest = self.sensors.readings().gpu;
        self.sensors.request(Job::Gpu);
        match (asked, latest) {
            (Some(asked), Some((at, sample))) if at >= asked => sample,
            _ => None,
        }
    }

    fn refresh_networks(&mut self) -> &Networks {
        let full = self
            .net_list_at
            .is_none_or(|t| t.elapsed() >= NET_LIST_REFRESH);
        let nets = self
            .networks
            .get_or_insert_with(Networks::new_with_refreshed_list);
        nets.refresh(full);
        if full {
            self.net_list_at = Some(Instant::now());
        }
        nets
    }

    fn cpu_mhz(&mut self) -> Option<u32> {
        if let Some((at, v)) = self.freq_cache {
            if at.elapsed() < FREQ_REFRESH {
                return v;
            }
        }
        self.sys.refresh_cpu_frequency();
        let f = self
            .sys
            .cpus()
            .iter()
            .map(|c| c.frequency())
            .max()
            .filter(|f| *f > 0)
            .map(|f| f as u32);
        self.freq_cache = Some((Instant::now(), f));
        f
    }
}

fn permille(pct: f32) -> u32 {
    (pct * 10.0).round().clamp(0.0, 1000.0) as u32
}

impl StatsSource for SysinfoSource {
    fn reset(&mut self) {
        // Prime CPU usage and network counters so the first sample covers one real interval.
        self.sys.refresh_cpu_usage();
        self.refresh_networks();
        self.last_net = Some(Instant::now());
        if self.temperatures {
            self.sensors.request(Job::Temps);
            self.temp_kick = Some(Instant::now());
        }
        // GPU in use by the previous stream: new utilisation baseline, so the first sample does
        // not average over the pause (and is ready one sample earlier).
        if self.gpu_kick.is_some() {
            self.gpu_kick = Some(Instant::now());
            self.sensors.request(Job::GpuReset);
        }
    }

    fn sample(&mut self, want: &KeyFilter) -> Stats {
        let mut s = Stats {
            ts: Some(now_ms()),
            ..Stats::default()
        };
        if want.wants_any(&["cpu", "cpu_cores"]) {
            self.sys.refresh_cpu_usage();
            s.cpu = Some(permille(self.sys.global_cpu_usage()));
            s.cpu_cores = Some(
                self.sys
                    .cpus()
                    .iter()
                    .map(|c| permille(c.cpu_usage()))
                    .collect(),
            );
        }
        if want.wants("cpu_mhz") {
            s.cpu_mhz = self.cpu_mhz();
        }
        let (cpu_temp, gpu_sensor_temp) = if want.wants_any(&["cpu_temp", "gpu_temp"]) {
            self.temps()
        } else {
            (None, None)
        };
        if want.wants("cpu_temp") {
            s.cpu_temp = cpu_temp;
        }
        if want.wants_any(&["mem_used", "mem_total"]) {
            self.sys.refresh_memory();
            s.mem_used = Some((self.sys.used_memory() / MIB) as u32);
            s.mem_total = Some((self.sys.total_memory() / MIB) as u32);
        }
        if want.wants_any(&["net_up", "net_down"]) {
            let now = Instant::now();
            let secs = self
                .last_net
                .map(|t| now.duration_since(t).as_secs_f64())
                .unwrap_or(0.0);
            self.last_net = Some(now);
            let nets = self.refresh_networks();
            if secs > 0.05 {
                let (mut rx, mut tx) = (0u64, 0u64);
                for (name, data) in nets.list() {
                    if !is_virtual_interface(name) {
                        rx += data.received();
                        tx += data.transmitted();
                    }
                }
                s.net_down = Some((rx as f64 / secs).round() as u64);
                s.net_up = Some((tx as f64 / secs).round() as u64);
            }
        }
        if want.wants_any(GPU_KEYS) {
            let g = self.gpu().unwrap_or_default();
            s.gpu = g.usage_permille;
            s.gpu_mem_used = g.mem_used_mib;
            s.gpu_mem_total = g.mem_total_mib;
            // `temperatures = false` turns off every temperature, the GPU's included.
            if self.temperatures {
                s.gpu_temp = g.temp_decicelsius.or(gpu_sensor_temp);
            }
        }
        want.apply(&mut s);
        s
    }
}

/// Deterministic fake statistics: CPU follows a triangle wave, memory and network are fixed.
#[derive(Debug, Default)]
pub struct SyntheticSource {
    n: u32,
}

impl StatsSource for SyntheticSource {
    fn reset(&mut self) {
        self.n = 0;
    }

    fn sample(&mut self, want: &KeyFilter) -> Stats {
        self.n += 1;
        let tri = (self.n % 20) as i32 - 10;
        let cpu = 100 + 40 * tri.unsigned_abs();
        let mut s = Stats {
            cpu: Some(cpu),
            cpu_cores: Some(vec![cpu, cpu / 2, 1000 - cpu, 0]),
            cpu_mhz: Some(3200),
            cpu_temp: Some(450 + tri * 5),
            gpu: None,
            gpu_temp: None,
            gpu_mem_used: None,
            gpu_mem_total: None,
            mem_used: Some(8123),
            mem_total: Some(32768),
            net_up: Some(1024 * self.n as u64),
            net_down: Some(4096 * self.n as u64),
            ts: Some(now_ms()),
        };
        want.apply(&mut s);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_filter() {
        let f = KeyFilter::only(vec!["cpu".into(), "ts".into()]);
        assert!(f.wants("cpu") && !f.wants("mem_used"));
        assert!(f.wants_any(&["cpu_cores", "cpu"]));
        let mut s = SyntheticSource::default().sample(&f);
        assert!(s.cpu.is_some() && s.mem_used.is_none() && s.ts.is_some());
        KeyFilter::all().apply(&mut s);
        assert!(s.cpu.is_some());
    }

    #[test]
    fn heuristics() {
        assert!(is_virtual_interface("lo0"));
        assert!(is_virtual_interface("utun3"));
        assert!(!is_virtual_interface("en0"));
        assert!(!is_virtual_interface("eth0"));
        assert!(is_cpu_sensor("PMU tdie1"));
        assert!(is_cpu_sensor("coretemp Package id 0"));
        assert!(is_cpu_sensor("k10temp Tctl"));
        assert!(!is_cpu_sensor("Battery CPU proximity"));
        assert!(!is_cpu_sensor("NAND CH0 temp"));
        assert!(is_gpu_sensor("GPU"));
        assert!(is_gpu_sensor("amdgpu edge"));
        assert!(!is_gpu_sensor("PMU tdie1"));
        assert!(!is_gpu_sensor("PMU TP1g"));
        assert_eq!(permille(12.34), 123);
        assert_eq!(permille(150.0), 1000);
        assert_eq!(permille(-1.0), 0);
    }

    /// Scripted GPU source for the plumbing tests.
    #[derive(Debug, Clone)]
    struct FakeGpu {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        resets: Arc<std::sync::atomic::AtomicUsize>,
        mode: FakeMode,
    }

    #[derive(Debug, Clone, Copy)]
    enum FakeMode {
        Fixed(GpuSample),
        /// Fixed values for the first call, then every call blocks this long.
        HangAfterFirst(GpuSample, Duration),
        Panic,
    }

    impl FakeGpu {
        fn new(mode: FakeMode) -> Self {
            FakeGpu {
                calls: Arc::default(),
                resets: Arc::default(),
                mode,
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl GpuSource for FakeGpu {
        fn sample(&mut self) -> Option<GpuSample> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            match self.mode {
                FakeMode::Fixed(s) => Some(s),
                FakeMode::HangAfterFirst(s, _) if n == 0 => Some(s),
                FakeMode::HangAfterFirst(s, d) => {
                    std::thread::sleep(d);
                    Some(s)
                }
                FakeMode::Panic => panic!("malformed OS data (test)"),
            }
        }

        fn name(&self) -> &'static str {
            "fake"
        }

        fn reset(&mut self) {
            self.resets.fetch_add(1, Ordering::SeqCst);
        }
    }

    const GPU: GpuSample = GpuSample {
        usage_permille: Some(425),
        temp_decicelsius: Some(613),
        mem_used_mib: Some(1910),
        mem_total_mib: Some(32768),
    };

    fn gpu_keys() -> KeyFilter {
        KeyFilter::only(GPU_KEYS.iter().map(|k| k.to_string()).collect())
    }

    /// Samples (as the stats ticker would, at a short cadence) until `ok` holds.
    fn sample_until(s: &mut SysinfoSource, want: &KeyFilter, ok: impl Fn(&Stats) -> bool) -> Stats {
        for _ in 0..500 {
            let st = s.sample(want);
            if ok(&st) {
                return st;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("condition not reached");
    }

    #[test]
    fn gpu_values_flow_through_the_sensor_thread() {
        let fake = FakeGpu::new(FakeMode::Fixed(GPU));
        let mut s = SysinfoSource::with_gpu(true, Box::new(fake.clone()));
        let want = gpu_keys();
        // Nothing was requested before the first sample: absent, never blocking.
        let first = s.sample(&want);
        assert_eq!(first.gpu, None);
        let st = sample_until(&mut s, &want, |st| st.gpu.is_some());
        assert_eq!(st.gpu, Some(425));
        assert_eq!(st.gpu_temp, Some(613));
        assert_eq!(st.gpu_mem_used, Some(1910));
        assert_eq!(st.gpu_mem_total, Some(32768));
        assert!(st.cpu.is_none() && st.mem_used.is_none() && st.ts.is_none());
        assert!(format!("{s:?}").contains("fake"), "{s:?}");
        // A stream restart re-baselines the source.
        s.reset();
        sample_until(&mut s, &want, |_| fake.resets.load(Ordering::SeqCst) == 1);
        // `temperatures = false` drops the GPU temperature too.
        let mut s = SysinfoSource::with_gpu(false, Box::new(FakeGpu::new(FakeMode::Fixed(GPU))));
        let st = sample_until(&mut s, &want, |st| st.gpu.is_some());
        assert_eq!(st.gpu_temp, None);
        assert_eq!(st.gpu_mem_used, Some(1910));
    }

    #[test]
    fn gpu_source_untouched_unless_gpu_keys_wanted() {
        let fake = FakeGpu::new(FakeMode::Fixed(GPU));
        let mut s = SysinfoSource::with_gpu(false, Box::new(fake.clone()));
        for _ in 0..3 {
            let st = s.sample(&KeyFilter::only(vec!["mem_used".into()]));
            assert!(st.gpu.is_none() && st.mem_used.is_some());
        }
        s.reset();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(fake.calls(), 0);
        assert!(s.sensors.tx.is_none(), "sensor thread started for nothing");
    }

    #[test]
    fn absent_and_malformed_gpu_readings() {
        let want = gpu_keys();
        let mut s = SysinfoSource::with_gpu(true, Box::new(gpu::NullGpu));
        for _ in 0..5 {
            let st = s.sample(&want);
            assert!(st.gpu.is_none() && st.gpu_mem_used.is_none() && st.gpu_mem_total.is_none());
            std::thread::sleep(Duration::from_millis(10));
        }
        let bad = GpuSample {
            usage_permille: Some(5000),
            temp_decicelsius: Some(-400),
            mem_used_mib: Some(12),
            mem_total_mib: Some(0),
        };
        let mut s = SysinfoSource::with_gpu(true, Box::new(FakeGpu::new(FakeMode::Fixed(bad))));
        let st = sample_until(&mut s, &want, |st| st.gpu_mem_used.is_some());
        assert_eq!((st.gpu, st.gpu_mem_total), (None, None));
        // No GPU-labelled sensor on this machine, or a plausible one.
        assert!(st.gpu_temp.is_none_or(|t| (1..1500).contains(&t)), "{st:?}");
    }

    #[test]
    fn hung_gpu_source_never_blocks_or_goes_stale() {
        let fake = FakeGpu::new(FakeMode::HangAfterFirst(GPU, Duration::from_secs(3)));
        let mut s = SysinfoSource::with_gpu(true, Box::new(fake.clone()));
        let want = gpu_keys();
        sample_until(&mut s, &want, |st| st.gpu.is_some());
        // The source now hangs in every call: samples stay fast and the old values are not
        // repeated once the reading they asked for is overdue.
        sample_until(&mut s, &want, |_| fake.calls() >= 2);
        for _ in 0..3 {
            let t0 = Instant::now();
            let st = s.sample(&want);
            assert!(t0.elapsed() < Duration::from_millis(20), "{:?}", t0.elapsed());
            assert_eq!(st.gpu, None);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn panicking_gpu_source_degrades_to_absent() {
        let fake = FakeGpu::new(FakeMode::Panic);
        let mut s = SysinfoSource::with_gpu(true, Box::new(fake.clone()));
        let want = gpu_keys();
        sample_until(&mut s, &want, |_| fake.calls() >= 1);
        for _ in 0..5 {
            let st = s.sample(&want);
            assert_eq!((st.gpu, st.gpu_mem_used), (None, None));
            std::thread::sleep(Duration::from_millis(10));
        }
        // Replaced by the null source after the panic: called once only.
        assert_eq!(fake.calls(), 1);
        assert!(format!("{s:?}").contains("none"), "{s:?}");
    }

    #[test]
    fn sysinfo_source_produces_sane_values() {
        let mut s = SysinfoSource::new(true);
        s.reset();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(100)));
        let st = s.sample(&KeyFilter::all());
        assert!(st.cpu.unwrap() <= 1000);
        assert!(!st.cpu_cores.as_ref().unwrap().is_empty());
        assert!(st.mem_total.unwrap() > 0);
        assert!(st.mem_used.unwrap() <= st.mem_total.unwrap());
        assert!(st.net_up.is_some() && st.net_down.is_some());
        if let Some(t) = st.cpu_temp {
            assert!((0..1500).contains(&t), "{t}");
        }
        // Whatever this machine's GPU source yields is in range (absent is fine).
        let mut g = st;
        for _ in 0..50 {
            if g.gpu.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            g = s.sample(&KeyFilter::all());
        }
        assert!(g.gpu.is_none_or(|u| u <= 1000), "{g:?}");
        if let (Some(u), Some(t)) = (g.gpu_mem_used, g.gpu_mem_total) {
            assert!(u <= t, "{g:?}");
        }
        // The background sensor read never blocks sampling.
        let t0 = Instant::now();
        let _ = s.sample(&KeyFilter::only(vec!["cpu_temp".into()]));
        assert!(
            t0.elapsed() < Duration::from_millis(20),
            "{:?}",
            t0.elapsed()
        );
        let only = s.sample(&KeyFilter::only(vec!["mem_used".into()]));
        assert!(only.cpu.is_none() && only.ts.is_none() && only.mem_used.is_some());
    }
}
