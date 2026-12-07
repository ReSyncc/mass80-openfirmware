//! The fakes (cargo feature `fake`; m80d's tests enable it): a chip with an 8 MB flash behind [`FakeConnector`], a
//! scripted USB world ([`FakePorts`]) on a fake clock ([`FakeClock`]), synthetic m80fw images ([`app_image`],
//! [`manifest`]), and (Unix) the pseudo-terminal console of the fake ROM peer ([`pty_console`]). Nothing here can
//! reach a device: no port is opened, nothing is enumerated.
//!
//! The chip's boot region is a synthetic one (a stand-in bootloader and the vendor partition layout of
//! `re/FINDINGS.md` §7), so its SHA-256 is [`FakeChip::boot_region_sha256`], not
//! [`crate::VENDOR_BOOT_REGION_SHA256`]: a test's [`crate::Expect`] passes the former.
//!
//! [`Fault`]s make the chip misbehave as README "Acceptance tests" lists (fw-flash added the faults and their
//! behaviour; the variants after `ConsoleSerial` are additions of fw-flash):
//! * `NoSync` — the connector's sync fails (`sync_failed`); `LostRace` — the connector's reset never reaches the chip
//!   ([`FlashError::Lost`]);
//! * `DisconnectAt { stage, byte }` — the connection drops in `"connecting"` (the first call after the connect),
//!   `"checking"` (before the first write), `"writing"` (during the first write) or `"verifying"` (after it), once
//!   `byte` bytes of that stage's transfers have passed; a write stops there (the sectors before it written, the one
//!   it is in erased and written up to it, the rest untouched); every later call fails `Lost`;
//! * `Mac`, `Revision` (None: unreadable), `Security` (flags), `ChipName` (name, security chip id), `FlashSize`,
//!   `FlashCryptCnt` — what the chip reports; `BootRegion` — a bootloader byte differs; `PartitionTable` — another
//!   table at 0x8000 (so the boot region's hash differs too); `InstalledApp` — the app slot's content;
//! * `ReadbackFlip { at }` — every read of flash address `at` returns that byte inverted; `Md5Wrong` — every MD5 is
//!   wrong; `BadWrite { at }` — the first write over `at` writes that byte inverted (a rewrite fixes it);
//! * `WatchdogFiresAfter(d)` — while the RTC watchdog is on, `d` after the connect (on the chip's clock,
//!   [`FakeChip::on_clock`]) the chip restarts itself out of the downloader: every later call fails `Lost`;
//! * `ConsoleSerial` — the console's USB serial number ([`FakePorts::chip_console`]); the default is the MAC as
//!   `A1:B2:C3:D4:E5:F6`.
use crate::image::{AppImage, Manifest};
use crate::partition::{self, Partition};
use crate::ports::{ConsolePort, PortEntry, PortWorld};
use crate::{
    hex, ChipInfo, Clock, Connector, FlashError, Flasher, Progress, SecurityInfo, APP_MAX,
    APP_OFFSET, BOOT_REGION, CHIP_ID_ESP32P4, CONSOLE_VID_PID, FLASH_SIZE, KEYBOARD_VID,
    LINK_VID_PID, PARTITION_TABLE,
};
use md5::Md5;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum Fault {
    NoSync,
    LostRace,
    DisconnectAt {
        stage: &'static str,
        byte: u64,
    },
    Mac(String),
    Revision(Option<u16>),
    Security(u32),
    BootRegion,
    InstalledApp(Vec<u8>),
    ReadbackFlip {
        at: u32,
    },
    Md5Wrong,
    WatchdogFiresAfter(Duration),
    ConsoleSerial(Option<String>),
    /// The chip's name and its security-info chip id (K6).
    ChipName(String, Option<u16>),
    /// The flash size the chip reports (K9).
    FlashSize(u32),
    /// The security info's flash crypt count (K10).
    FlashCryptCnt(u32),
    /// Another partition table at 0x8000 (K12; the boot region's hash changes with it).
    PartitionTable(Vec<Partition>),
    /// The first write over flash address `at` writes that byte inverted (a rewrite writes it right).
    BadWrite {
        at: u32,
    },
}

#[derive(Debug)]
struct ChipState {
    flash: Vec<u8>,
    healthy_boot_sha256: [u8; 32],
    chip: String,
    chip_id: Option<u16>,
    mac: String,
    revision: Option<u16>,
    flash_size: u32,
    security_flags: u32,
    flash_crypt_cnt: u32,
    console_serial: Option<String>,
    watchdogs_on: bool,
    in_downloader: bool,
    connected: bool,
    connected_at: Duration,
    writes: u32,
    stage_bytes: (String, u64),
    clock: FakeClock,
    calls: Vec<String>,
    faults: Vec<Fault>,
}

/// The chip: flash contents, MAC, revision, security, the RTC watchdog's state; records every call. A clone is the
/// same chip (shared state), so a test keeps one and gives another to [`FakeConnector::new`].
#[derive(Debug, Clone)]
pub struct FakeChip {
    state: Arc<Mutex<ChipState>>,
}

/// Chunk size of the fake's progress reports.
const CHUNK: usize = 0x1_0000;
/// The flash's erase unit.
const SECTOR: usize = 0x1000;

/// The default console serial for a MAC: `A1:B2:C3:D4:E5:F6`.
fn mac_serial(mac: &str) -> Option<String> {
    let m = crate::normal_mac(mac)?.to_ascii_uppercase();
    Some(
        m.as_bytes()
            .chunks(2)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join(":"),
    )
}

impl FakeChip {
    /// A healthy unit: P4 v1.3, 8 MB, security off, a boot region whose SHA-256 is `boot_region_sha256()`,
    /// the vendor partition table, `installed` at 0x10000.
    pub fn unit(mac: &str, installed: &[u8]) -> FakeChip {
        let mut flash = vec![0xFF; FLASH_SIZE as usize];
        let boot = BOOT_REGION.start as usize;
        let stand_in: Vec<u8> = b"m80-flash fake 2nd-stage bootloader "
            .iter()
            .copied()
            .cycle()
            .take(0x5000)
            .collect();
        flash[boot] = 0xE9;
        flash[boot + 1..boot + stand_in.len()].copy_from_slice(&stand_in[1..]);
        let pt = PARTITION_TABLE.start as usize;
        flash[pt..pt + 0xC00].copy_from_slice(&partition::encode(&partition::vendor_table()));
        let app = APP_OFFSET as usize;
        let n = installed.len().min(APP_MAX as usize);
        flash[app..app + n].copy_from_slice(&installed[..n]);
        let healthy_boot_sha256 =
            Sha256::digest(&flash[BOOT_REGION.start as usize..BOOT_REGION.end as usize]).into();
        FakeChip {
            state: Arc::new(Mutex::new(ChipState {
                flash,
                healthy_boot_sha256,
                chip: "esp32p4".into(),
                chip_id: Some(CHIP_ID_ESP32P4),
                mac: mac.to_string(),
                revision: Some(103),
                flash_size: FLASH_SIZE,
                security_flags: 0,
                flash_crypt_cnt: 0,
                console_serial: mac_serial(mac),
                watchdogs_on: true,
                in_downloader: false,
                connected: false,
                connected_at: Duration::ZERO,
                writes: 0,
                stage_bytes: (String::new(), 0),
                clock: FakeClock::new(),
                calls: vec![],
                faults: vec![],
            })),
        }
    }
    /// The chip with `fault` (see the module docs).
    pub fn with(self, fault: Fault) -> FakeChip {
        {
            let mut s = self.lock();
            match &fault {
                Fault::Mac(m) => s.mac = m.clone(),
                Fault::Revision(r) => s.revision = *r,
                Fault::Security(f) => s.security_flags = *f,
                Fault::ChipName(name, id) => {
                    s.chip = name.clone();
                    s.chip_id = *id;
                }
                Fault::FlashSize(n) => s.flash_size = *n,
                Fault::FlashCryptCnt(n) => s.flash_crypt_cnt = *n,
                Fault::ConsoleSerial(serial) => s.console_serial = serial.clone(),
                Fault::BootRegion => {
                    let at = BOOT_REGION.start as usize + 0x100;
                    s.flash[at] ^= 0x01;
                }
                Fault::PartitionTable(parts) => {
                    let pt = PARTITION_TABLE.start as usize;
                    s.flash[pt..pt + 0xC00].copy_from_slice(&partition::encode(parts));
                }
                Fault::InstalledApp(bytes) => {
                    let app = APP_OFFSET as usize;
                    s.flash[app..app + APP_MAX as usize].fill(0xFF);
                    let n = bytes.len().min(APP_MAX as usize);
                    s.flash[app..app + n].copy_from_slice(&bytes[..n]);
                }
                _ => {}
            }
            s.faults.push(fault);
        }
        self
    }
    /// The chip runs on `clock` (the watchdog's time); by default on a clock of its own.
    pub fn on_clock(self, clock: &FakeClock) -> FakeChip {
        self.lock().clock = clock.clone();
        self
    }
    /// The healthy unit's boot region hash (what a test's [`crate::Expect`] passes); `BootRegion` and
    /// `PartitionTable` faults make the chip's actual region differ from it.
    pub fn boot_region_sha256(&self) -> [u8; 32] {
        self.lock().healthy_boot_sha256
    }
    pub fn flash(&self) -> Vec<u8> {
        self.lock().flash.clone()
    }
    /// Every call, in order: `connect`, `watchdogs_off`, `chip`, `security`, `read 0x<addr> 0x<len>`,
    /// `md5 0x<addr> 0x<len>`, `write_region 0x<addr> 0x<len>`, `hard_reset`.
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }
    /// Whether the RTC watchdogs are still on (until `watchdogs_off`).
    pub fn watchdogs_on(&self) -> bool {
        self.lock().watchdogs_on
    }
    /// Whether the chip sits in its ROM downloader (connected and not reset since).
    pub fn in_downloader(&self) -> bool {
        self.lock().in_downloader
    }
    /// The USB serial number of the chip's console.
    pub fn console_serial(&self) -> Option<String> {
        self.lock().console_serial.clone()
    }
    fn lock(&self) -> MutexGuard<'_, ChipState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl ChipState {
    fn has(&self, f: impl Fn(&Fault) -> bool) -> bool {
        self.faults.iter().any(f)
    }
    /// The stage a call belongs to, for `DisconnectAt`.
    fn stage(&self, writing: bool) -> &'static str {
        if writing && self.writes == 0 {
            "writing"
        } else if self.writes > 0 {
            "verifying"
        } else {
            "checking"
        }
    }
    /// Before every call: the chip is still there, its watchdog has not fired, and the connection does not drop
    /// before `bytes` of this stage pass. Ok(None) to go on, Ok(Some(n)) to transfer only `n` bytes and then drop.
    fn enter(
        &mut self,
        what: String,
        writing: bool,
        bytes: u64,
    ) -> Result<Option<u64>, FlashError> {
        let stage = self.stage(writing);
        self.enter_in(what, stage, writing, bytes)
    }
    fn enter_in(
        &mut self,
        what: String,
        stage: &'static str,
        writing: bool,
        bytes: u64,
    ) -> Result<Option<u64>, FlashError> {
        self.calls.push(what);
        if !self.connected {
            return Err(FlashError::Lost("the chip is gone".into()));
        }
        let fires = self.faults.iter().find_map(|f| match f {
            Fault::WatchdogFiresAfter(d) => Some(*d),
            _ => None,
        });
        if let Some(d) = fires {
            if self.watchdogs_on && self.clock.elapsed().saturating_sub(self.connected_at) >= d {
                self.connected = false;
                self.in_downloader = false;
                return Err(FlashError::Lost(
                    "the chip restarted (its RTC watchdog fired)".into(),
                ));
            }
        }
        if self.stage_bytes.0 != stage {
            self.stage_bytes = (stage.into(), 0);
        }
        let at = self.faults.iter().find_map(|f| match f {
            Fault::DisconnectAt { stage: s, byte } if *s == stage => Some(*byte),
            _ => None,
        });
        let before = self.stage_bytes.1;
        self.stage_bytes.1 += bytes;
        match at {
            Some(b) if b <= before + bytes && (bytes > 0 || b <= before) => {
                let n = b.saturating_sub(before).min(bytes);
                if writing {
                    Ok(Some(n))
                } else {
                    self.connected = false;
                    Err(FlashError::Lost(format!(
                        "the cable went ({stage}, after {b} bytes)"
                    )))
                }
            }
            _ => Ok(None),
        }
    }
}

fn range(addr: u32, len: u32) -> Result<std::ops::Range<usize>, FlashError> {
    let end = u64::from(addr) + u64::from(len);
    if end > u64::from(FLASH_SIZE) {
        return Err(FlashError::Other(format!(
            "0x{addr:x}+0x{len:x} is past the end of the flash"
        )));
    }
    Ok(addr as usize..end as usize)
}

fn report(progress: Progress<'_>, total: usize) {
    let mut done = 0;
    while done < total {
        done = (done + CHUNK).min(total);
        progress(done as u64, total as u64);
    }
}

/// The chip in its ROM downloader, as the connector hands it out.
#[derive(Debug)]
struct FakeFlasher {
    chip: FakeChip,
}

impl Flasher for FakeFlasher {
    fn watchdogs_off(&mut self) -> Result<(), FlashError> {
        let mut s = self.chip.lock();
        s.enter_in("watchdogs_off".into(), "connecting", false, 0)?;
        s.watchdogs_on = false;
        Ok(())
    }
    fn chip(&mut self) -> Result<ChipInfo, FlashError> {
        let mut s = self.chip.lock();
        s.enter("chip".into(), false, 0)?;
        Ok(ChipInfo {
            chip: s.chip.clone(),
            revision: s.revision.unwrap_or(ChipInfo::REVISION_UNKNOWN),
            mac: s.mac.clone(),
            flash_size: s.flash_size,
        })
    }
    fn security(&mut self) -> Result<SecurityInfo, FlashError> {
        let mut s = self.chip.lock();
        s.enter("security".into(), false, 0)?;
        Ok(SecurityInfo {
            flags: s.security_flags,
            flash_crypt_cnt: s.flash_crypt_cnt,
            chip_id: s.chip_id,
        })
    }
    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError> {
        let r = range(addr, len)?;
        let bytes = {
            let mut s = self.chip.lock();
            s.enter(format!("read 0x{addr:x} 0x{len:x}"), false, u64::from(len))?;
            let mut bytes = s.flash[r.clone()].to_vec();
            for f in &s.faults {
                if let Fault::ReadbackFlip { at } = f {
                    if r.contains(&(*at as usize)) {
                        bytes[*at as usize - r.start] ^= 0xFF;
                    }
                }
            }
            bytes
        };
        report(progress, bytes.len());
        Ok(bytes)
    }
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
        let r = range(addr, len)?;
        let mut s = self.chip.lock();
        s.enter(format!("md5 0x{addr:x} 0x{len:x}"), false, 0)?;
        let mut d: [u8; 16] = <Md5 as md5::Digest>::digest(&s.flash[r]).into();
        if s.has(|f| matches!(f, Fault::Md5Wrong)) {
            d[0] ^= 0xFF;
        }
        Ok(d)
    }
    fn write_region(
        &mut self,
        addr: u32,
        data: &[u8],
        progress: Progress<'_>,
    ) -> Result<(), FlashError> {
        let r = range(addr, data.len() as u32)?;
        let mut s = self.chip.lock();
        let stop = s.enter(
            format!("write_region 0x{addr:x} 0x{:x}", data.len()),
            true,
            data.len() as u64,
        )?;
        let n = stop.map_or(data.len(), |n| n as usize);
        let mut data = data.to_vec();
        if s.writes == 0 {
            for f in &s.faults {
                if let Fault::BadWrite { at } = f {
                    if r.contains(&(*at as usize)) {
                        data[*at as usize - r.start] ^= 0xFF;
                    }
                }
            }
        }
        // the stub erases each 4 KiB sector just before it writes into it
        let mut done = 0;
        while done < n {
            let pos = r.start + done;
            let sector = pos / SECTOR * SECTOR;
            s.flash[sector..sector + SECTOR].fill(0xFF);
            let upto = (sector + SECTOR - r.start).min(n);
            s.flash[pos..r.start + upto].copy_from_slice(&data[done..upto]);
            done = upto;
        }
        s.writes += 1;
        if stop.is_some() {
            s.connected = false;
            return Err(FlashError::Lost(format!(
                "the cable went while writing (after {n} bytes)"
            )));
        }
        drop(s);
        report(progress, data.len());
        Ok(())
    }
    fn hard_reset(&mut self) -> Result<(), FlashError> {
        let mut s = self.chip.lock();
        s.enter("hard_reset".into(), false, 0)?;
        s.watchdogs_on = true;
        s.in_downloader = false;
        s.connected = false;
        Ok(())
    }
}

/// Connects a console to its chip: the reset and the sync succeed unless the chip has `NoSync` or `LostRace`.
/// [`FakeConnector::on_bus`] also guards the session with the port guard over that bus.
#[derive(Debug)]
pub struct FakeConnector {
    chip: FakeChip,
    bus: Option<Arc<FakePorts>>,
}

impl FakeConnector {
    pub fn new(chip: &FakeChip) -> FakeConnector {
        FakeConnector {
            chip: chip.clone(),
            bus: None,
        }
    }
    /// A connector whose flashers re-check `bus` before every operation ([`crate::ports::guarded`]); it takes only
    /// consoles that `bus` opened.
    pub fn on_bus(chip: &FakeChip, bus: Arc<FakePorts>) -> FakeConnector {
        FakeConnector {
            chip: chip.clone(),
            bus: Some(bus),
        }
    }
}

impl Connector for FakeConnector {
    fn connect(&self, port: Box<dyn ConsolePort>) -> Result<Box<dyn Flasher>, FlashError> {
        self.connect_at(port).map(|(f, _)| f)
    }
    fn connect_at(
        &self,
        port: Box<dyn ConsolePort>,
    ) -> Result<(Box<dyn Flasher>, Option<Instant>), FlashError> {
        let entry = {
            let any: Box<dyn std::any::Any> = port;
            any.downcast::<FakeConsole>().ok().map(|c| c.entry)
        };
        let mut s = self.chip.lock();
        s.calls.push("connect".into());
        if s.has(|f| matches!(f, Fault::LostRace)) {
            return Err(FlashError::Lost(
                "the console went before the reset reached it".into(),
            ));
        }
        if s.has(|f| matches!(f, Fault::NoSync)) {
            return Err(FlashError::tagged(
                "sync_failed",
                "the chip did not answer the sync",
            ));
        }
        s.connected = true;
        s.in_downloader = true;
        s.connected_at = s.clock.elapsed();
        s.writes = 0;
        s.stage_bytes = (String::new(), 0);
        if s.has(|f| {
            matches!(
                f,
                Fault::DisconnectAt {
                    stage: "connecting",
                    ..
                }
            )
        }) {
            s.connected = false;
        }
        let at = s.clock.now();
        drop(s);
        let flasher: Box<dyn Flasher> = Box::new(FakeFlasher {
            chip: self.chip.clone(),
        });
        match &self.bus {
            None => Ok((flasher, Some(at))),
            Some(bus) => {
                let entry = entry.ok_or_else(|| {
                    FlashError::Other("refused: not a console of this fake bus".into())
                })?;
                let world: Arc<dyn PortWorld> = bus.clone();
                Ok((crate::ports::guarded(flasher, world, entry), Some(at)))
            }
        }
    }
}

/// A clock whose time moves only by `sleep` and `advance` (never sleeps for real). A clone is the same clock.
#[derive(Debug, Clone)]
pub struct FakeClock {
    start: Instant,
    elapsed: Arc<Mutex<Duration>>,
}

impl Default for FakeClock {
    fn default() -> Self {
        FakeClock::new()
    }
}

impl FakeClock {
    pub fn new() -> FakeClock {
        FakeClock {
            start: Instant::now(),
            elapsed: Arc::new(Mutex::new(Duration::ZERO)),
        }
    }
    /// Time since the clock was made.
    pub fn elapsed(&self) -> Duration {
        *self.elapsed.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn advance(&self, d: Duration) {
        *self.elapsed.lock().unwrap_or_else(|e| e.into_inner()) += d;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        self.start + self.elapsed()
    }
    fn sleep(&self, d: Duration) {
        self.advance(d);
    }
}

/// An opened fake console.
#[derive(Debug)]
struct FakeConsole {
    entry: PortEntry,
}
impl ConsolePort for FakeConsole {}

#[derive(Debug, Clone)]
struct Shown {
    entry: PortEntry,
    from: Duration,
    until: Option<Duration>,
}

/// A scripted USB world: steps such as "keyboard unplugged at t", "console appears at t for d ms". Times are the
/// clock's [`FakeClock::elapsed`].
#[derive(Debug)]
pub struct FakePorts {
    clock: FakeClock,
    shown: Mutex<Vec<Shown>>,
    opened: Mutex<Vec<String>>,
    listed_at: Mutex<Vec<Duration>>,
    busy: Mutex<Vec<String>>,
    failing: Mutex<Vec<(Duration, Duration)>>,
}

/// m80fw's link port (303a:4001, product "m80fw").
pub fn link_entry(path: &str) -> PortEntry {
    PortEntry {
        path: path.into(),
        vid: Some(LINK_VID_PID.0),
        pid: Some(LINK_VID_PID.1),
        serial: None,
        product: Some("m80fw".into()),
    }
}
/// The ROM's / safe mode's console (303a:1001); `serial` as the USB serial number (the MAC on the unit, FU-H11).
pub fn console_entry(path: &str, serial: Option<&str>) -> PortEntry {
    PortEntry {
        path: path.into(),
        vid: Some(CONSOLE_VID_PID.0),
        pid: Some(CONSOLE_VID_PID.1),
        serial: serial.map(Into::into),
        product: Some("USB JTAG/serial debug unit".into()),
    }
}
/// The key-matrix controller (4d57:0080), a device on the bus that is not a serial port.
pub fn controller_entry() -> PortEntry {
    PortEntry {
        path: "usb:4d57:0080".into(),
        vid: Some(KEYBOARD_VID),
        pid: Some(0x0080),
        serial: None,
        product: Some("Mass 80".into()),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakePorts {
    /// An empty bus.
    pub fn new(clock: &FakeClock) -> FakePorts {
        FakePorts {
            clock: clock.clone(),
            shown: Mutex::new(vec![]),
            opened: Mutex::new(vec![]),
            listed_at: Mutex::new(vec![]),
            busy: Mutex::new(vec![]),
            failing: Mutex::new(vec![]),
        }
    }
    /// `entry` is on the bus from `from` until `until` (None: for ever).
    pub fn show(&self, entry: PortEntry, from: Duration, until: Option<Duration>) {
        lock(&self.shown).push(Shown { entry, from, until });
    }
    /// The keyboard running m80fw from now until `unplugged_at` (None: stays): its link port at `path` and the
    /// key-matrix controller.
    pub fn keyboard(&self, path: &str, unplugged_at: Option<Duration>) {
        let now = self.clock.elapsed();
        self.show(link_entry(path), now, unplugged_at);
        self.show(controller_entry(), now, unplugged_at);
    }
    /// The console at `path` from `at`, for `stays` (None: stays).
    pub fn console(&self, path: &str, serial: Option<&str>, at: Duration, stays: Option<Duration>) {
        self.show(console_entry(path, serial), at, stays.map(|d| at + d));
    }
    /// `chip`'s console (with its serial, [`FakeChip::console_serial`]) at `path` from `at`, for `stays`.
    pub fn chip_console(&self, chip: &FakeChip, path: &str, at: Duration, stays: Option<Duration>) {
        self.console(path, chip.console_serial().as_deref(), at, stays);
    }
    /// Another program holds the port at `path`: opening it fails (`ResourceBusy`) while it is listed.
    pub fn hold(&self, path: &str) {
        lock(&self.busy).push(path.into());
    }
    /// The enumeration fails from `from` for `d`.
    pub fn fail_listing(&self, from: Duration, d: Duration) {
        lock(&self.failing).push((from, from + d));
    }
    /// The paths `open_console` opened, in order.
    pub fn opened(&self) -> Vec<String> {
        lock(&self.opened).clone()
    }
    /// When `list` was called (the clock's elapsed time), in order.
    pub fn listed_at(&self) -> Vec<Duration> {
        lock(&self.listed_at).clone()
    }
    fn listing(&self, t: Duration) -> Vec<PortEntry> {
        lock(&self.shown)
            .iter()
            .filter(|s| s.from <= t && s.until.is_none_or(|u| t < u))
            .map(|s| s.entry.clone())
            .collect()
    }
}

impl PortWorld for FakePorts {
    fn list(&self) -> std::io::Result<Vec<PortEntry>> {
        let t = self.clock.elapsed();
        lock(&self.listed_at).push(t);
        if lock(&self.failing).iter().any(|&(a, b)| a <= t && t < b) {
            return Err(std::io::Error::other("the fake enumeration fails"));
        }
        Ok(self.listing(t))
    }
    fn open_console(&self, entry: &PortEntry) -> std::io::Result<Box<dyn ConsolePort>> {
        if !entry.is_console() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a 303a:1001 console",
            ));
        }
        // as the stub's: a console listed at that path now (the serial is the port guard's to compare, P3)
        let t = self.clock.elapsed();
        let listed = self
            .listing(t)
            .iter()
            .any(|e| e.path == entry.path && e.is_console());
        if !listed {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the console is gone",
            ));
        }
        if lock(&self.busy).contains(&entry.path) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                "another program holds the port",
            ));
        }
        lock(&self.opened).push(entry.path.clone());
        Ok(Box::new(FakeConsole {
            entry: entry.clone(),
        }))
    }
}

/// A structurally valid app image (one segment that starts with the app descriptor; the checksum; the appended
/// SHA-256) for ESP32-P4 revisions 0.0–1.99, 8 MB DIO 40 MHz, with this project, version and ELF SHA-256.
pub fn app_image(project: &str, version: &str, elf_sha256: [u8; 32]) -> Vec<u8> {
    app_image_sized(project, version, elf_sha256, 1000)
}

/// [`app_image`] whose segment carries `extra` bytes after the descriptor (an image of about `extra + 0x140` bytes).
pub fn app_image_sized(
    project: &str,
    version: &str,
    elf_sha256: [u8; 32],
    extra: usize,
) -> Vec<u8> {
    let mut desc = vec![0u8; 256];
    desc[..4].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
    let mut put = |at: usize, max: usize, s: &str| {
        let b = s.as_bytes();
        desc[at..at + b.len().min(max - 1)].copy_from_slice(&b[..b.len().min(max - 1)]);
    };
    put(16, 32, version);
    put(48, 32, project);
    put(80, 16, "09:32:00");
    put(96, 16, "Nov 14 2026");
    put(112, 32, "v5.5.1");
    desc[144..176].copy_from_slice(&elf_sha256);
    let mut seg = desc;
    seg.extend((0..extra as u32).map(|i| (i.wrapping_mul(7).wrapping_add(3)) as u8));
    let mut img = vec![0xE9, 1, 2, 0x30];
    img.extend_from_slice(&0x4FF0_0000u32.to_le_bytes()); // entry
    img.extend_from_slice(&[0xEE, 0, 0, 0]); // wp pin, drive settings
    img.extend_from_slice(&CHIP_ID_ESP32P4.to_le_bytes());
    img.push(0); // min_chip_rev (deprecated)
    img.extend_from_slice(&0u16.to_le_bytes()); // min_chip_rev_full
    img.extend_from_slice(&199u16.to_le_bytes()); // max_chip_rev_full
    img.extend_from_slice(&[0; 4]);
    img.push(1); // hash_appended
    img.extend_from_slice(&0x4FF0_0020u32.to_le_bytes());
    img.extend_from_slice(&(seg.len() as u32).to_le_bytes());
    let sum = seg.iter().fold(0xEFu8, |a, b| a ^ b);
    img.extend_from_slice(&seg);
    let ck = crate::image::checksum_at(img.len());
    img.resize(ck, 0);
    img.push(sum);
    let sha: [u8; 32] = Sha256::digest(&img).into();
    img.extend_from_slice(&sha);
    img
}

/// The manifest `tools/hw/preflight.sh --manifest` would write for `bytes` (an image from [`app_image`] or any that
/// parses), with the `hw` profile and protocol major 1.
pub fn manifest(bytes: &[u8]) -> Manifest {
    let img: AppImage =
        crate::image::parse_app_image(bytes).expect("fake::manifest needs an image that parses");
    let desc = img
        .desc
        .clone()
        .unwrap_or_else(|| panic!("fake::manifest needs an app descriptor"));
    let build = crate::image::build_id(&desc).unwrap_or_else(|| "0".repeat(16));
    Manifest(serde_json::json!({
        "v": 1,
        "project": desc.project,
        "version": desc.version,
        "build": format!("{build}-hw"),
        "sha256": hex(&Sha256::digest(bytes)),
        "size": bytes.len(),
        "chip_id": img.chip_id,
        "rev_min": img.min_rev,
        "rev_max": img.max_rev,
        "flash": {"size_mb": img.flash.size >> 20, "mode": img.flash.mode, "freq_mhz": img.flash.freq_mhz},
        "proto": 1,
        "idf": desc.idf,
        "built": format!("{} {}", desc.date, desc.time),
        "made_by": "m80_flash::fake",
    }))
}

/// The simulated DTR/RTS of a [`pty_console`]: what [`crate::EspflashConnector`] did with the lines
/// (`reset_into_downloader`, `hard_reset`), for the fake ROM peer to act on and tests to read.
#[cfg(unix)]
#[derive(Debug, Clone, Default)]
pub struct PtyLines(Arc<Mutex<Vec<&'static str>>>);

#[cfg(unix)]
impl PtyLines {
    pub(crate) fn push(&self, event: &'static str) {
        lock(&self.0).push(event);
    }
    /// What the connector did with the lines, in order.
    pub fn events(&self) -> Vec<&'static str> {
        lock(&self.0).clone()
    }
}

/// The slave end of a pseudo-terminal pair as a console, the only port besides [`crate::ports::SystemPorts`]'
/// that [`crate::EspflashConnector`] takes (with the `fake` feature): the espflash wrapper runs unchanged on it,
/// except that the reset lines are [`PtyLines`] (a pseudo-terminal has no DTR/RTS).
#[cfg(unix)]
#[derive(Debug)]
pub struct PtyConsole {
    pub(crate) slave: serialport::TTYPort,
    pub(crate) entry: PortEntry,
    pub(crate) lines: PtyLines,
}
#[cfg(unix)]
impl ConsolePort for PtyConsole {}

/// A new pseudo-terminal pair (`serialport::TTYPort::pair`, no device involved): the console for
/// [`crate::EspflashConnector`] (listed as a `303a:1001` with `serial`), the master end for the fake ROM peer, and the
/// simulated reset lines.
#[cfg(unix)]
pub fn pty_console(
    serial: Option<&str>,
) -> std::io::Result<(Box<dyn ConsolePort>, serialport::TTYPort, PtyLines)> {
    // `TTYPort::pair` uses ptsname(3), whose result lives in a static buffer on macOS: two pairs made at once by
    // parallel tests could both open the same slave. One at a time.
    static PAIRS: Mutex<()> = Mutex::new(());
    let (master, slave) = {
        let _one = lock(&PAIRS);
        serialport::TTYPort::pair().map_err(std::io::Error::other)?
    };
    let lines = PtyLines::default();
    let mut entry = console_entry("pty", serial);
    entry.path = slave_name(&slave);
    Ok((
        Box::new(PtyConsole {
            slave,
            entry,
            lines: lines.clone(),
        }),
        master,
        lines,
    ))
}

#[cfg(unix)]
fn slave_name(slave: &serialport::TTYPort) -> String {
    use serialport::SerialPort;
    slave.name().unwrap_or_else(|| "pty".into())
}
