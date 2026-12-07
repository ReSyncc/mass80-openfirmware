//! The fake world of the `fw` feature's tests (fw-host): an m80d service in-process with an environment of fakes —
//! nothing here reaches a device, a real port or the owner's files.
//!
//! * the keyboard running m80fw: an m80-sim behind a connector the test points at a sim or at nothing (the keyboard
//!   in flash mode, unplugged), with INFO's `boot_count` rewritten when a test says so (the sim always reports 0);
//! * the USB bus: [`Bus`], a `PortWorld` whose entries the test sets (the link port, the key-matrix controller, the
//!   ROM's console), opening only a `303a:1001` it lists;
//! * the chip: `m80_flash::fake::FakeChip` behind [`Chips`], a `Connector` that guards its flashers with the guard
//!   crate's port re-check over [`Bus`] and plays the bus's part (the console leaves at the hard reset and when the
//!   cable goes);
//! * the clock of the guard (`FakeClock`, shared with the chip); the job's waits run on tokio's paused clock;
//! * the bundled image, keyboard records and journals in temporary directories.

#![allow(dead_code)]

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_flash::fake::{self, FakeChip, FakeClock, FakeConnector};
use m80_flash::image::Manifest;
use m80_flash::ports::{ConsolePort, PortEntry, PortWorld};
use m80_flash::{Connector, FlashError, Flasher, Progress};
use m80_ipc::api::fw::FwStatus;
use m80_link::{BoxTransport, Connector as LinkConnector, FnConnector};
use m80_proto::chan::control::Info;
use m80_proto::{Deframer, Frame, Kind, Message, Value as Cbor};
use m80_sim::{Sim, SimConfig};
use m80d::features::fw::{FwEnv, FwFeature, SleepGuard};
use m80d::{Extensions, Feature};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::common::{self, Harness};

pub const KB: &str = "a1b2c3d4e5f6";
pub const KB_SERIAL: &str = "A1:B2:C3:D4:E5:F6";
pub const OTHER: &str = "0a1b2c3d4e5f";
pub const CONSOLE_PATH: &str = "/dev/cu.usbmodem21401";
pub const LINK_PATH: &str = "/dev/cu.usbmodem21401";
/// The fixtures' builds.
pub const B010: &str = "0f1e2d3c4b5a6978";
pub const B020: &str = "e82efec393f8f089";
pub const B030: &str = "1a2b3c4d5e6f7a8b";
pub const B040: &str = "5d6e7f8091a2b3c4";
pub const B030_STRAY: &str = "9f8e7d6c5b4a3928";

pub fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/contracts/fw-update/fixtures")
}

pub fn fixture(name: &str) -> Value {
    let p = fixtures_dir().join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

// ---- images ----------------------------------------------------------------------------------------------------

/// A synthetic m80fw image of `version` whose build id is `build16` (16 hex digits), and its `hw` manifest.
pub fn image(version: &str, build16: &str, extra: usize) -> (Vec<u8>, Manifest) {
    let mut elf = [0x5au8; 32];
    for (i, b) in elf.iter_mut().take(8).enumerate() {
        *b = u8::from_str_radix(&build16[2 * i..2 * i + 2], 16).unwrap();
    }
    let bytes = fake::app_image_sized("m80fw", version, elf, extra);
    let m = fake::manifest(&bytes);
    (bytes, m)
}

/// [`image`] whose header names the chip revisions `rev_min..=rev_max` (the appended SHA-256 made again).
pub fn image_rev(version: &str, build16: &str, rev_min: u16, rev_max: u16) -> (Vec<u8>, Manifest) {
    let (mut bytes, _) = std_image(version, build16);
    bytes[14] = (rev_min / 100) as u8;
    bytes[15..17].copy_from_slice(&rev_min.to_le_bytes());
    bytes[17..19].copy_from_slice(&rev_max.to_le_bytes());
    let n = bytes.len() - 32;
    use sha2::Digest;
    let h = sha2::Sha256::digest(&bytes[..n]);
    bytes[n..].copy_from_slice(&h);
    let m = fake::manifest(&bytes);
    (bytes, m)
}

/// The standard images: 0.1.0, 0.2.0, 0.3.0 (the bundled one), 0.4.0, of distinct sizes.
pub fn img010() -> (Vec<u8>, Manifest) {
    image("0.1.0", B010, 3000)
}
pub fn img020() -> (Vec<u8>, Manifest) {
    image("0.2.0", B020, 5000)
}
pub fn img030() -> (Vec<u8>, Manifest) {
    image("0.3.0", B030, 7000)
}
pub fn img040() -> (Vec<u8>, Manifest) {
    image("0.4.0", B040, 9000)
}

/// The standard image of `version` when its build is the standard one, else a synthetic one.
pub fn std_image(version: &str, build16: &str) -> (Vec<u8>, Manifest) {
    match (version, build16) {
        ("0.1.0", B010) => img010(),
        ("0.2.0", B020) => img020(),
        ("0.3.0", B030) => img030(),
        ("0.4.0", B040) => img040(),
        _ => image(version, build16, 4000),
    }
}

pub fn sha_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Writes an image and its manifest (`<path>.json`).
pub fn write_image(path: &Path, img: &(Vec<u8>, Manifest)) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, &img.0).unwrap();
    std::fs::write(
        format!("{}.json", path.display()),
        serde_json::to_vec_pretty(&img.1).unwrap(),
    )
    .unwrap();
}

// ---- the bus ---------------------------------------------------------------------------------------------------

pub fn link_port() -> PortEntry {
    PortEntry {
        path: LINK_PATH.into(),
        vid: Some(0x303A),
        pid: Some(0x4001),
        serial: Some("M80-A1B2C3D4E5F6".into()),
        product: Some(m80_link::transport::M80FW_USB_PRODUCT.into()),
    }
}

pub fn console(serial: Option<&str>) -> PortEntry {
    fake::console_entry(CONSOLE_PATH, serial)
}

pub fn controller() -> PortEntry {
    fake::controller_entry()
}

/// The USB bus as the test sets it.
#[derive(Debug, Default)]
pub struct Bus {
    entries: Mutex<Vec<PortEntry>>,
    opened: Mutex<Vec<String>>,
    busy: Mutex<Vec<String>>,
    lists: AtomicU32,
    fail: AtomicBool,
}

/// A console the bus opened.
#[derive(Debug)]
pub struct Opened {
    pub entry: PortEntry,
}
impl ConsolePort for Opened {}

impl Bus {
    pub fn set(&self, e: Vec<PortEntry>) {
        *self.entries.lock().unwrap() = e;
    }
    pub fn add(&self, e: PortEntry) {
        self.entries.lock().unwrap().push(e);
    }
    pub fn entries(&self) -> Vec<PortEntry> {
        self.entries.lock().unwrap().clone()
    }
    /// The keyboard running m80fw: its link port and the key-matrix controller.
    pub fn keyboard(&self) {
        self.set(vec![link_port(), controller()]);
    }
    /// The ROM's console (and the controller), the keyboard's own serial.
    pub fn console(&self) {
        self.set(vec![console(Some(KB_SERIAL)), controller()]);
    }
    pub fn unplug(&self) {
        self.set(vec![]);
    }
    /// The consoles leave the bus (the chip left the downloader, or the cable went).
    pub fn remove_consoles(&self) {
        self.entries.lock().unwrap().retain(|e| !e.is_console());
    }
    /// Opening `path` fails: another program holds it.
    pub fn hold(&self, path: &str) {
        self.busy.lock().unwrap().push(path.into());
    }
    pub fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }
    pub fn lists(&self) -> u32 {
        self.lists.load(Ordering::SeqCst)
    }
    pub fn fail_listing(&self, on: bool) {
        self.fail.store(on, Ordering::SeqCst);
    }
}

impl PortWorld for Bus {
    fn list(&self) -> io::Result<Vec<PortEntry>> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            return Err(io::Error::other("the test bus fails"));
        }
        Ok(self.entries())
    }
    fn open_console(&self, entry: &PortEntry) -> io::Result<Box<dyn ConsolePort>> {
        if !entry.is_console() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a 303a:1001 console",
            ));
        }
        let listed = self
            .entries()
            .iter()
            .any(|e| e.path == entry.path && e.is_console() && e.serial == entry.serial);
        if !listed {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the console is gone",
            ));
        }
        if self.busy.lock().unwrap().contains(&entry.path) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "Resource busy (os error 16)",
            ));
        }
        self.opened.lock().unwrap().push(entry.path.clone());
        Ok(Box::new(Opened {
            entry: entry.clone(),
        }))
    }
}

// ---- the chip --------------------------------------------------------------------------------------------------

/// What the device side does at the hard reset (the bus) — and a gate a test can hold an operation at.
#[derive(Debug, Default)]
pub struct Script {
    /// The next `n` connects lose the race (the console goes before the reset reaches it; m80fw takes USB).
    pub lose_next: AtomicU32,
    /// The connect takes this long on the guard's clock (a slow sync: the watchdog budget).
    pub slow_connect_ms: AtomicU32,
    /// Held operations: `connecting` (the watchdogs off), `read_installed` (reading the installed app back, its
    /// progress at 0), `write` (its progress at half), `verify` (the read-back after the MD5, its progress at half).
    pub gate: Mutex<Option<Gate>>,
}

/// A gate: the job's operation `at` waits until the test opens it (the test sees `reached`).
#[derive(Debug, Clone)]
pub struct Gate {
    pub at: &'static str,
    pub reached: Arc<AtomicBool>,
    pub open: Arc<AtomicBool>,
}

impl Gate {
    pub fn new(at: &'static str) -> Gate {
        Gate {
            at,
            reached: Arc::new(AtomicBool::new(false)),
            open: Arc::new(AtomicBool::new(false)),
        }
    }
    fn wait(&self) {
        self.reached.store(true, Ordering::SeqCst);
        // at most 2 minutes (real time): a test that failed before opening it must not hang its runtime's shutdown
        let until = std::time::Instant::now() + Duration::from_secs(120);
        while !self.open.load(Ordering::SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    /// Waits (real time) until the job's operation reached the gate.
    pub async fn reached(&self) {
        // real time (the operation runs on the blocking pool): generous for a loaded machine
        for _ in 0..30_000 {
            if self.reached.load(Ordering::SeqCst) {
                return;
            }
            tokio::task::yield_now().await;
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the job never reached the gate {}", self.at);
    }
    pub fn open(&self) {
        self.open.store(true, Ordering::SeqCst);
    }
}

/// The chips behind the console: the current `FakeChip` (a test may put another one in), guarded by the port re-check
/// over the bus.
#[derive(Debug)]
pub struct Chips {
    pub chip: Mutex<FakeChip>,
    pub bus: Arc<Bus>,
    pub clock: FakeClock,
    pub script: Arc<Script>,
    pub connects: AtomicU32,
}

impl Chips {
    pub fn chip(&self) -> FakeChip {
        self.chip.lock().unwrap().clone()
    }
    pub fn put(&self, chip: FakeChip) {
        *self.chip.lock().unwrap() = chip.on_clock(&self.clock);
    }
}

/// The fake flasher with the bus's part played and the test's gates.
#[derive(Debug)]
struct Played {
    inner: Box<dyn Flasher>,
    bus: Arc<Bus>,
    script: Arc<Script>,
    reads: u32,
    md5s: u32,
    written: bool,
}

impl Played {
    fn gate(&self, at: &str) {
        let g = self.script.gate.lock().unwrap().clone();
        if let Some(g) = g.filter(|g| g.at == at) {
            g.wait();
        }
    }
    fn lost<T>(&self, r: Result<T, FlashError>) -> Result<T, FlashError> {
        if matches!(r, Err(FlashError::Lost(_))) {
            // the cable went or the chip restarted: its console is gone
            self.bus.remove_consoles();
        }
        r
    }
}

impl Flasher for Played {
    fn watchdogs_off(&mut self) -> Result<(), FlashError> {
        self.gate("connecting");
        let r = self.inner.watchdogs_off();
        self.lost(r)
    }
    fn chip(&mut self) -> Result<m80_flash::ChipInfo, FlashError> {
        let r = self.inner.chip();
        self.lost(r)
    }
    fn security(&mut self) -> Result<m80_flash::SecurityInfo, FlashError> {
        let r = self.inner.security();
        self.lost(r)
    }
    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError> {
        self.reads += 1;
        if addr == m80_flash::APP_OFFSET && len > 0x200 {
            if self.written {
                progress(u64::from(len) / 2, u64::from(len));
                self.gate("verify");
            } else {
                progress(0, u64::from(len));
                self.gate("read_installed");
            }
        }
        let r = self.inner.read(addr, len, progress);
        self.lost(r)
    }
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
        self.md5s += 1;
        let r = self.inner.md5(addr, len);
        self.lost(r)
    }
    fn write_region(
        &mut self,
        addr: u32,
        data: &[u8],
        progress: Progress<'_>,
    ) -> Result<(), FlashError> {
        progress(data.len() as u64 / 2, data.len() as u64);
        self.gate("write");
        self.written = true;
        let r = self.inner.write_region(addr, data, progress);
        self.lost(r)
    }
    fn hard_reset(&mut self) -> Result<(), FlashError> {
        let r = self.inner.hard_reset();
        if r.is_ok() {
            // the chip leaves the downloader: the console goes (the firmware it starts is the test's to bring up)
            self.bus.remove_consoles();
        }
        self.lost(r)
    }
}

impl Connector for Chips {
    fn connect(&self, port: Box<dyn ConsolePort>) -> Result<Box<dyn Flasher>, FlashError> {
        self.connect_at(port).map(|(f, _)| f)
    }
    fn connect_at(
        &self,
        port: Box<dyn ConsolePort>,
    ) -> Result<(Box<dyn Flasher>, Option<std::time::Instant>), FlashError> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        let any: Box<dyn std::any::Any> = port;
        let opened = any
            .downcast::<Opened>()
            .map_err(|_| FlashError::Other("not a console of the test bus".into()))?;
        let entry = opened.entry.clone();
        let lose = loop {
            let n = self.script.lose_next.load(Ordering::SeqCst);
            if n == 0 {
                break false;
            }
            if self
                .script
                .lose_next
                .compare_exchange(n, n - 1, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                break true;
            }
        };
        if lose {
            // m80fw won: the console left, its link port came
            self.bus.set(vec![link_port(), controller()]);
            return Err(FlashError::Lost(
                "the console went before the reset reached it".into(),
            ));
        }
        let chip = self.chip();
        let (f, at) = match FakeConnector::new(&chip).connect_at(opened) {
            Ok(x) => x,
            Err(e) => {
                // no answer to the sync: the chip started its firmware (the console left)
                self.bus.set(vec![link_port(), controller()]);
                return Err(e);
            }
        };
        let slow = self.script.slow_connect_ms.load(Ordering::SeqCst);
        if slow > 0 {
            self.clock.advance(Duration::from_millis(u64::from(slow)));
        }
        let played: Box<dyn Flasher> = Box::new(Played {
            inner: f,
            bus: self.bus.clone(),
            script: self.script.clone(),
            reads: 0,
            md5s: 0,
            written: false,
        });
        let world: Arc<dyn PortWorld> = self.bus.clone();
        Ok((m80_flash::ports::guarded(played, world, entry), at))
    }
}

// ---- the keyboard's link ---------------------------------------------------------------------------------------

/// What the link connector reaches: a sim, or nothing (flash mode, unplugged).
#[derive(Clone, Default)]
pub struct Keyboard {
    pub sim: Arc<Mutex<Option<Sim>>>,
    /// INFO `boot_count` as the service sees it (None: as the sim says, 0).
    pub boot_count: Arc<Mutex<Option<u64>>>,
    pub connects: Arc<AtomicU32>,
    pub roots: Arc<Mutex<Vec<tempfile::TempDir>>>,
}

impl Keyboard {
    /// A sim of m80fw `fw_ver` reporting INFO `build` `<build16>-hw`, the keyboard `KB`.
    pub fn sim(&self, fw_ver: &str, build16: &str) -> Sim {
        let root = tempfile::tempdir().unwrap();
        let mut sc = SimConfig::new(root.path());
        sc.fw = "m80fw".into();
        sc.fw_ver = fw_ver.into();
        sc.device_id = vec![0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6];
        sc.info_extra = vec![("build".into(), Cbor::text(format!("{build16}-hw")))];
        let sim = Sim::new(sc).unwrap();
        self.roots.lock().unwrap().push(root);
        sim
    }

    /// A sim of `fw` `fw_ver` reporting INFO `build` as given (None: no build key).
    pub fn sim_with(&self, fw: &str, fw_ver: &str, build: Option<&str>) -> Sim {
        let root = tempfile::tempdir().unwrap();
        let mut sc = SimConfig::new(root.path());
        sc.fw = fw.into();
        sc.fw_ver = fw_ver.into();
        sc.device_id = vec![0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6];
        sc.info_extra = build
            .map(|b| vec![("build".into(), Cbor::text(b))])
            .unwrap_or_default();
        let sim = Sim::new(sc).unwrap();
        self.roots.lock().unwrap().push(root);
        sim
    }

    /// The keyboard runs `fw_ver` / `build16` from now on (the service links to it).
    pub fn run(&self, fw_ver: &str, build16: &str) -> Sim {
        let sim = self.sim(fw_ver, build16);
        self.set(Some(sim.clone()));
        sim
    }

    /// Points the link at `sim` (None: nothing answers); the old one's session drops.
    pub fn set(&self, sim: Option<Sim>) {
        let old = std::mem::replace(&mut *self.sim.lock().unwrap(), sim);
        if let Some(old) = old {
            old.set_online(false);
        }
    }

    pub fn current(&self) -> Option<Sim> {
        self.sim.lock().unwrap().clone()
    }

    /// INFO `boot_count` the service sees (None: the sim's 0).
    pub fn boot_count(&self, n: Option<u64>) {
        *self.boot_count.lock().unwrap() = n;
    }

    pub fn connector(&self) -> Arc<FnConnector> {
        let kb = self.clone();
        Arc::new(FnConnector::new("fw-world://keyboard", move || {
            let kb = kb.clone();
            Box::pin(async move {
                kb.connects.fetch_add(1, Ordering::SeqCst);
                let Some(sim) = kb.current() else {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        "no USB serial device",
                    ));
                };
                let dev: BoxTransport = sim.connector().connect().await?;
                let (svc, mine) = tokio::io::duplex(256 * 1024);
                tokio::spawn(pump(dev, mine, kb.boot_count.clone()));
                Ok(Box::new(svc) as BoxTransport)
            })
        }))
    }
}

/// Copies bytes between the service and the sim, rewriting INFO responses' `boot_count`.
async fn pump(
    dev: BoxTransport,
    mine: tokio::io::DuplexStream,
    boot_count: Arc<Mutex<Option<u64>>>,
) {
    let (mut dev_rd, mut dev_wr) = tokio::io::split(dev);
    let (mut my_rd, mut my_wr) = tokio::io::split(mine);
    let up = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut my_rd, &mut dev_wr).await;
        let _ = dev_wr.shutdown().await;
    });
    let mut deframer = Deframer::new(m80_proto::MAX_FRAME);
    let mut buf = vec![0u8; 8192];
    loop {
        let n = match dev_rd.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut out = vec![];
        for mut f in deframer.feed(&buf[..n]) {
            let over = *boot_count.lock().unwrap();
            if let (0, Kind::Rsp, m80_proto::chan::control::method::INFO, Some(bc)) =
                (f.chan, f.kind, f.method, over)
            {
                if let Ok(mut info) = Info::decode(&f.payload) {
                    info.boot_count = Some(bc);
                    f = Frame::new(f.chan, f.kind, f.seq, f.method, info.encode());
                }
            }
            out.extend(f.encode().unwrap());
        }
        if my_wr.write_all(&out).await.is_err() {
            break;
        }
    }
    let _ = my_wr.shutdown().await;
    up.abort();
}

// ---- sleep -----------------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Awake {
    pub holds: AtomicU32,
    pub held: Arc<AtomicU32>,
}

#[derive(Debug)]
struct AwakeHold(Arc<AtomicU32>);
impl Drop for AwakeHold {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl SleepGuard for Awake {
    fn hold(&self, _why: &str) -> Box<dyn Send> {
        self.holds.fetch_add(1, Ordering::SeqCst);
        self.held.fetch_add(1, Ordering::SeqCst);
        Box::new(AwakeHold(self.held.clone()))
    }
}

// ---- the world -------------------------------------------------------------------------------------------------

/// A keyboard record to write first: (device, fw_ver, build, chip revision).
pub type RecordSeed = (String, Option<String>, Option<String>, Option<u16>);

/// How a world starts.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The keyboard links running this (fw_ver, build16); None: not linked.
    pub linked: Option<(String, String)>,
    /// Instead of `linked`: the keyboard links running (fw, fw_ver, INFO build) exactly as given.
    pub link_raw: Option<(String, String, Option<String>)>,
    /// What the bus shows at the start (None: the keyboard's link port when linked, else nothing).
    pub bus: Option<Vec<PortEntry>>,
    /// The app in the chip's slot.
    pub installed: Vec<u8>,
    /// The bundled image (None: no bundled directory).
    pub bundled: Option<(Vec<u8>, Manifest)>,
    /// Keyboard records to write first: (device, fw_ver, build, revision).
    pub records: Vec<RecordSeed>,
    /// A journal to write first.
    pub journal: Option<Value>,
    /// Stored images (with their manifests) to put in the store first.
    pub stored: Vec<(Vec<u8>, Manifest)>,
    /// Keyboard record fields to set (previous_sha256, target_sha256).
    pub previous: Option<String>,
    /// An inert environment instead of the fakes.
    pub inert: bool,
    /// Without `journal`: a resolved journal of this job (the next job is this + 1; the fixtures' first is 7).
    pub last_job_id: Option<u64>,
    /// The journal file's raw text (an unreadable one).
    pub journal_text: Option<String>,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            linked: Some(("0.2.0".into(), B020.into())),
            link_raw: None,
            bus: None,
            installed: img020().0,
            bundled: Some(img030()),
            records: vec![],
            journal: None,
            stored: vec![],
            previous: None,
            inert: false,
            last_job_id: Some(6),
            journal_text: None,
        }
    }
}

impl Setup {
    pub fn linked(fw_ver: &str, build16: &str) -> Setup {
        Setup {
            linked: Some((fw_ver.into(), build16.into())),
            installed: std_image(fw_ver, build16).0,
            ..Setup::default()
        }
    }
    /// Not linked; the ROM's console on the bus; the keyboard known by its record.
    pub fn console(fw_ver: &str, build16: &str) -> Setup {
        Setup {
            linked: None,
            bus: Some(vec![console(Some(KB_SERIAL)), controller()]),
            installed: std_image(fw_ver, build16).0,
            records: vec![(
                KB.into(),
                Some(fw_ver.into()),
                Some(format!("{build16}-hw")),
                Some(103),
            )],
            ..Setup::default()
        }
    }
}

/// What a world is made of (kept across a service restart).
pub struct Parts {
    pub kb: Keyboard,
    pub bus: Arc<Bus>,
    pub chips: Arc<Chips>,
    pub clock: FakeClock,
    pub locked: Arc<AtomicBool>,
    pub awake: Arc<Awake>,
    pub dir: tempfile::TempDir,
    pub bundled_dir: Option<tempfile::TempDir>,
    pub inert: bool,
    pub boot_region: [u8; 32],
}

pub struct World {
    pub t: Harness,
    pub p: Parts,
}

impl std::ops::Deref for World {
    type Target = Parts;
    fn deref(&self) -> &Parts {
        &self.p
    }
}

impl World {
    pub fn data_dir(&self) -> PathBuf {
        self.dir.path().join("fw")
    }

    pub async fn new(setup: Setup) -> World {
        let dir = tempfile::tempdir().unwrap();
        let fw_dir = dir.path().join("fw");
        std::fs::create_dir_all(fw_dir.join("keyboards")).unwrap();
        let mut records = setup.records.clone();
        if let Some((v, b)) = &setup.linked {
            if !records.iter().any(|r| r.0 == KB) {
                records.push((KB.into(), Some(v.clone()), Some(format!("{b}-hw")), None));
            }
        }
        for (dev, v, b, rev) in &records {
            let chip = rev.map(|r| {
                json!({"revision": r, "flash_size": 8388608, "security_flags": 0,
                       "boot_region_sha256": "00".repeat(32), "recorded_ms": 0})
            });
            let prev = if dev == KB {
                setup.previous.clone()
            } else {
                None
            };
            let r = json!({"v": 1, "device_id": dev, "first_seen_ms": 0, "last_linked_ms": 0, "fw_ver": v,
                           "build": b, "chip": chip, "previous_sha256": prev, "target_sha256": null});
            std::fs::write(
                fw_dir.join("keyboards").join(format!("{dev}.json")),
                r.to_string(),
            )
            .unwrap();
        }
        for img in &setup.stored {
            let sha = sha_hex(&img.0);
            std::fs::create_dir_all(fw_dir.join("images")).unwrap();
            std::fs::write(fw_dir.join("images").join(format!("{sha}.bin")), &img.0).unwrap();
            std::fs::write(
                fw_dir.join("images").join(format!("{sha}.json")),
                serde_json::to_vec(&img.1).unwrap(),
            )
            .unwrap();
        }
        match (&setup.journal, setup.last_job_id) {
            _ if setup.journal_text.is_some() => std::fs::write(
                fw_dir.join("journal.json"),
                setup.journal_text.as_deref().unwrap(),
            )
            .unwrap(),
            (Some(j), _) => std::fs::write(fw_dir.join("journal.json"), j.to_string()).unwrap(),
            (None, Some(id)) => {
                // a resolved journal, so that the first job's id is the fixtures' (7)
                let mut j = fixture("journal_updated.json");
                j["job_id"] = json!(id);
                std::fs::write(fw_dir.join("journal.json"), j.to_string()).unwrap();
            }
            (None, None) => {}
        }
        let bundled_dir = setup.bundled.as_ref().map(|img| {
            let d = tempfile::tempdir().unwrap();
            write_image(&d.path().join("m80fw.bin"), img);
            d
        });
        let clock = FakeClock::new();
        let bus = Arc::new(Bus::default());
        let chip = FakeChip::unit(KB, &setup.installed).on_clock(&clock);
        let boot_region = chip.boot_region_sha256();
        let chips = Arc::new(Chips {
            chip: Mutex::new(chip),
            bus: bus.clone(),
            clock: clock.clone(),
            script: Arc::new(Script::default()),
            connects: AtomicU32::new(0),
        });
        let kb = Keyboard::default();
        match &setup.bus {
            Some(e) => bus.set(e.clone()),
            None if setup.linked.is_some() => bus.keyboard(),
            None => {}
        }
        if let Some((v, b)) = &setup.linked {
            kb.run(v, b);
        }
        if let Some((fw, v, b)) = &setup.link_raw {
            kb.set(Some(kb.sim_with(fw, v, b.as_deref())));
        }
        let locked = Arc::new(AtomicBool::new(false));
        let awake = Arc::new(Awake::default());
        let linked = setup.linked.is_some() || setup.link_raw.is_some();
        World::boot(
            Parts {
                kb,
                bus,
                chips,
                clock,
                locked,
                awake,
                dir,
                bundled_dir,
                inert: setup.inert,
                boot_region,
            },
            linked,
        )
        .await
    }

    /// Starts the service over `p`.
    async fn boot(p: Parts, linked: bool) -> World {
        let fw_dir = p.dir.path().join("fw");
        let env = if p.inert {
            FwEnv::inert(fw_dir.clone())
        } else {
            let l = p.locked.clone();
            let ports: Arc<dyn PortWorld> = p.bus.clone();
            let connector: Arc<dyn Connector> = p.chips.clone();
            let sleep: Arc<dyn SleepGuard> = p.awake.clone();
            FwEnv {
                data_dir: fw_dir.clone(),
                bundled_dir: p.bundled_dir.as_ref().map(|d| d.path().to_path_buf()),
                ports,
                connector,
                clock: Arc::new(p.clock.clone()),
                locked: Arc::new(move || l.load(Ordering::SeqCst)),
                sleep,
                boot_region_sha256: p.boot_region,
            }
        };
        let mut ext = Extensions::default();
        ext.insert(env);
        let sd = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
        let config = common::base_config(store.path());
        let link: Arc<dyn LinkConnector> = p.kb.connector();
        let t = common::start_with_ext(sim, link, config, sd, store, ext);
        let w = World { t, p };
        if linked {
            w.t.linked(1).await;
            // the record is up to date and the status shows the linked keyboard
            w.until("the linked keyboard", |s| {
                s.keyboard
                    .as_ref()
                    .is_some_and(|k| k.linked && (k.recorded || k.fw.as_deref() != Some("m80fw")))
            })
            .await;
        } else {
            w.status().await;
        }
        w
    }

    /// Stops the service (as `m80d stop`, a crash or a logout ends a job) and starts a new one on the same files
    /// and the same world (README "When the app or the service dies").
    pub async fn reopen(self) -> World {
        let World { t, p } = self;
        t.shutdown().await;
        let linked = p.kb.current().is_some();
        World::boot(p, linked).await
    }

    /// The keyboard took REBOOT bootloader (route `command`): its link port goes, then (`after` later) its console
    /// comes; the old firmware no longer answers on the link.
    pub async fn flash_mode(&self, after: Duration) {
        let sim = self.kb.current().expect("a linked keyboard");
        timeout(
            Duration::from_secs(600),
            sim.wait_until(|s| !s.reboots_requested.is_empty()),
        )
        .await
        .expect("REBOOT bootloader reached the keyboard");
        self.kb.set(None);
        self.bus.set(vec![controller()]);
        tokio::time::sleep(after).await;
        // the console with the chip's own USB serial (`Fault::ConsoleSerial` changes it)
        let serial = self.chips.chip().console_serial();
        self.bus.set(vec![console(serial.as_deref()), controller()]);
    }

    /// The firmware `fw_ver` / `build16` starts and links (its link port on the bus).
    pub fn boots(&self, fw_ver: &str, build16: &str) {
        self.bus.keyboard();
        self.kb.run(fw_ver, build16);
    }

    /// Waits for the job's stage `stage`.
    pub async fn stage(&self, stage: m80_ipc::api::fw::Stage) -> FwStatus {
        self.until(&format!("stage {stage:?}"), |s| stage_of(s) == Some(stage))
            .await
    }

    /// A whole update by command to the bundled 0.3.0 (the keyboard links with it); the finished status.
    pub async fn update_by_command(&self) -> FwStatus {
        self.start(json!({"kind": "bundled"}), Value::Null).await;
        self.flash_mode(Duration::from_secs(1)).await;
        self.stage(m80_ipc::api::fw::Stage::Restarting).await;
        self.boots("0.3.0", B030);
        self.finished().await
    }

    /// Waits until the job's operation held by `g` reached it: its stage first (on the paused clock), then the
    /// gate itself (the operation runs on the blocking pool, where the clock does not move).
    pub async fn reach(&self, g: &Gate) {
        let stage = match g.at {
            "connecting" => m80_ipc::api::fw::Stage::Connecting,
            "read_installed" => m80_ipc::api::fw::Stage::Checking,
            "write" => m80_ipc::api::fw::Stage::Writing,
            _ => m80_ipc::api::fw::Stage::Verifying,
        };
        self.stage(stage).await;
        g.reached().await;
    }

    /// Holds the job's operation `at` (see [`Script::gate`]) until the gate is opened.
    pub fn gate(&self, at: &'static str) -> Gate {
        let g = Gate::new(at);
        *self.chips.script.gate.lock().unwrap() = Some(g.clone());
        g
    }

    pub fn fw(&self) -> &FwFeature {
        self.t.h.feature::<FwFeature>().expect("the fw feature")
    }

    /// One `fw.*` call: the result, or the error object as JSON.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, Value> {
        let p = (!params.is_null()).then_some(params);
        self.fw()
            .call(&self.t.h, method, p)
            .await
            .map_err(|e| serde_json::to_value(e).unwrap())
    }

    pub async fn status(&self) -> FwStatus {
        self.fw().status().await
    }

    pub async fn status_json(&self) -> Value {
        self.call("fw.status", Value::Null).await.unwrap()
    }

    /// `fw.check` for `source`.
    pub async fn check(&self, source: Value) -> Value {
        self.call("fw.check", json!({"source": source}))
            .await
            .unwrap()
    }

    /// `fw.check`, then `fw.start` confirming what it showed; the job id.
    pub async fn start(&self, source: Value, extra: Value) -> u64 {
        let c = self.check(source.clone()).await;
        assert_eq!(c["refusals"], json!([]), "{c}");
        let mut p = json!({"source": source, "confirm": {"sha256": c["image"]["sha256"], "device_id": c["keyboard"]["device_id"]}});
        if let Some(o) = extra.as_object() {
            for (k, v) in o {
                if k == "allow_older" {
                    p["confirm"]["allow_older"] = v.clone();
                } else {
                    p[k] = v.clone();
                }
            }
        }
        let r = self
            .call("fw.start", p)
            .await
            .unwrap_or_else(|e| panic!("fw.start: {e}"));
        r["job_id"].as_u64().unwrap()
    }

    /// The `fw` notifications (every one, as the topic sends them).
    pub fn subscribe(&self) -> Notes {
        let (tx, rx) = mpsc::channel(4096);
        let task = self.fw().subscribe(&self.t.h, "fw", tx).unwrap();
        Notes { rx, _task: task }
    }

    /// Waits (on the paused clock) until the status satisfies `pred`.
    pub async fn until(&self, what: &str, pred: impl Fn(&FwStatus) -> bool) -> FwStatus {
        let mut n = self.subscribe();
        let s = self.status().await;
        if pred(&s) {
            return s;
        }
        n.until(what, pred).await
    }

    /// Waits until the job has a result; the status then.
    pub async fn finished(&self) -> FwStatus {
        self.until("the job's result", |s| {
            s.job.as_ref().is_some_and(|j| j.result.is_some())
        })
        .await
    }

    pub fn problems(&self) -> Vec<String> {
        self.t
            .h
            .status()
            .problems
            .into_iter()
            .map(|p| p.id)
            .filter(|id| id.starts_with("fw."))
            .collect()
    }

    pub fn problem(&self, id: &str) -> Option<m80_ipc::api::service::Problem> {
        self.t.h.status().problems.into_iter().find(|p| p.id == id)
    }

    pub fn journal(&self) -> Option<Value> {
        let p = self.data_dir().join("journal.json");
        std::fs::read_to_string(p)
            .ok()
            .map(|t| serde_json::from_str(&t).unwrap())
    }

    pub fn record(&self, dev: &str) -> Option<Value> {
        let p = self
            .data_dir()
            .join("keyboards")
            .join(format!("{dev}.json"));
        std::fs::read_to_string(p)
            .ok()
            .map(|t| serde_json::from_str(&t).unwrap())
    }

    pub fn stored(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.data_dir().join("images"))
            .map(|rd| {
                rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    pub async fn shutdown(self) {
        self.t.shutdown().await;
    }
}

/// The `fw` notifications of one subscription.
pub struct Notes {
    pub rx: mpsc::Receiver<String>,
    _task: tokio::task::JoinHandle<()>,
}

impl Notes {
    pub async fn next(&mut self) -> FwStatus {
        let line = timeout(Duration::from_secs(3600), self.rx.recv())
            .await
            .expect("no fw notification within an hour (paused clock)")
            .expect("the subscription ended");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["method"], "fw");
        serde_json::from_value(v["params"].clone()).unwrap()
    }

    pub async fn until(&mut self, what: &str, pred: impl Fn(&FwStatus) -> bool) -> FwStatus {
        let r = timeout(Duration::from_secs(3600), async {
            loop {
                let s = self.next().await;
                if pred(&s) {
                    return s;
                }
            }
        })
        .await;
        r.unwrap_or_else(|_| panic!("timed out waiting for {what}"))
    }

    /// Everything received so far without waiting.
    pub fn drain(&mut self) -> Vec<FwStatus> {
        let mut v = vec![];
        while let Ok(line) = self.rx.try_recv() {
            let n: Value = serde_json::from_str(&line).unwrap();
            v.push(serde_json::from_value(n["params"].clone()).unwrap());
        }
        v
    }
}

pub fn stage_of(s: &FwStatus) -> Option<m80_ipc::api::fw::Stage> {
    s.job.as_ref().map(|j| j.stage)
}

pub fn result_kind(s: &FwStatus) -> Option<String> {
    s.job
        .as_ref()
        .and_then(|j| j.result.as_ref())
        .map(|r| r.reason.kind.clone())
}

// ---- comparing with the fixtures -------------------------------------------------------------------------------

/// The fixture's images (realistic ≈1.1 MB files whose hashes stand for the real ones) mapped to this world's
/// synthetic ones by version and build: `(version, build) → (sha256, size, idf, built)`.
#[derive(Debug, Default, Clone)]
pub struct ImageMap(pub Vec<((String, String), Value)>);

impl ImageMap {
    pub fn standard() -> ImageMap {
        let mut m = ImageMap::default();
        for img in [img010(), img020(), img030(), img040()] {
            m.add(&img);
        }
        m
    }
    pub fn add(&mut self, img: &(Vec<u8>, Manifest)) {
        let man = &img.1;
        self.0.push((
            (man.version().unwrap().to_string(), man.build().unwrap().to_string()),
            json!({"sha256": sha_hex(&img.0), "size": img.0.len(), "idf": man.idf(), "built": man.built()}),
        ));
    }
    fn get(&self, version: &str, build: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|((v, b), _)| v == version && b == build)
            .map(|(_, x)| x)
    }
}

/// Every `*_ms` member set to 0 (times are compared loosely), images mapped, progress totals mapped from the
/// fixture's sizes to the images'.
pub fn normalize(v: &Value, images: &ImageMap) -> Value {
    let mut v = v.clone();
    let mut sizes: Vec<(u64, u64)> = vec![];
    fn walk(v: &mut Value, images: &ImageMap, sizes: &mut Vec<(u64, u64)>) {
        match v {
            Value::Object(o) => {
                if let (Some(Value::String(ver)), Some(Value::String(b)), Some(_)) = (
                    o.get("version").cloned(),
                    o.get("build").cloned(),
                    o.get("sha256").cloned(),
                ) {
                    if let Some(x) = images.get(&ver, &b) {
                        let old = o.get("size").and_then(Value::as_u64).unwrap_or(0);
                        let new = x["size"].as_u64().unwrap();
                        sizes.push((old, new));
                        for k in ["sha256", "size", "idf", "built"] {
                            if o.contains_key(k) {
                                o.insert(k.into(), x[k].clone());
                            }
                        }
                    }
                }
                for (k, x) in o.iter_mut() {
                    if k.ends_with("_ms") && x.is_u64() {
                        *x = json!(0);
                    } else {
                        walk(x, images, sizes);
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, images, sizes)),
            _ => {}
        }
    }
    walk(&mut v, images, &mut sizes);
    // progress totals: the fixture's sizes of the images are the world's sizes
    fn prog(v: &mut Value, sizes: &[(u64, u64)]) {
        match v {
            Value::Object(o) => {
                if let Some(Value::Object(p)) = o.get_mut("progress") {
                    let total = p.get("total").and_then(Value::as_u64).unwrap_or(0);
                    if let Some((_, new)) = sizes.iter().find(|(old, _)| *old == total) {
                        let done = p.get("done").and_then(Value::as_u64).unwrap_or(0);
                        let d = if done == total {
                            *new
                        } else if done == 0 {
                            0
                        } else {
                            done * new / total.max(1)
                        };
                        p.insert("total".into(), json!(new));
                        p.insert("done".into(), json!(d));
                    }
                }
                for (_, x) in o.iter_mut() {
                    prog(x, sizes);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| prog(x, sizes)),
            _ => {}
        }
    }
    prog(&mut v, &sizes);
    v
}

/// The sizes of the realistic images of the fixtures (their `progress` totals).
pub fn fixture_sizes() -> Vec<(u64, u64)> {
    vec![
        (1_015_808, img010().0.len() as u64),
        (1_098_752, img020().0.len() as u64),
        (1_123_456, img030().0.len() as u64),
        (1_150_976, img040().0.len() as u64),
    ]
}

/// [`normalize`] that also maps progress totals by the fixture's known image sizes (a status whose image is not in
/// it, e.g. `checking` with only the previous image's total).
pub fn norm(v: &Value) -> Value {
    let images = ImageMap::standard();
    let mut out = normalize(v, &images);
    fn prog(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if let Some(Value::Object(p)) = o.get_mut("progress") {
                    let total = p.get("total").and_then(Value::as_u64).unwrap_or(0);
                    if let Some((_, new)) =
                        fixture_sizes().into_iter().find(|(old, _)| *old == total)
                    {
                        let done = p.get("done").and_then(Value::as_u64).unwrap_or(0);
                        let d = if done == total {
                            new
                        } else if done == 0 {
                            0
                        } else {
                            done * new / total.max(1)
                        };
                        p.insert("total".into(), json!(new));
                        p.insert("done".into(), json!(d));
                    }
                }
                for (_, x) in o.iter_mut() {
                    prog(x);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(prog),
            _ => {}
        }
    }
    prog(&mut out);
    out
}

/// `Reason.detail` is informative (fixtures README): compared as `null` or not only.
pub fn without_details(v: &Value) -> Value {
    let mut v = v.clone();
    fn walk(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if o.contains_key("kind") && o.contains_key("text") && o.contains_key("next") {
                    o.remove("detail");
                }
                o.values_mut().for_each(walk);
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    v
}

/// A status as compared with a fixture: normalized, details dropped, file paths dropped.
pub fn comparable(v: &Value) -> Value {
    let mut v = without_details(&norm(v));
    fn walk(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if let Some(p) = o.get_mut("path") {
                    if p.is_string() {
                        *p = json!("<path>");
                    }
                }
                o.values_mut().for_each(walk);
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    v
}

/// The first difference of two JSON values (for messages).
pub fn diff(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                let d = diff(
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    &format!("{at}.{k}"),
                );
                if d.is_some() {
                    return d;
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (p, q))| diff(p, q, &format!("{at}[{i}]"))),
        _ if a == b => None,
        _ => Some(format!("{at}: {a} != {b}")),
    }
}

/// Asserts `have` equals the fixture's `want` (both made comparable).
pub fn assert_like(have: &Value, want: &Value, what: &str) {
    let (h, w) = (comparable(have), comparable(want));
    if let Some(d) = diff(&h, &w, "") {
        panic!("{what}: {d}\n have: {h}\n want: {w}");
    }
}
