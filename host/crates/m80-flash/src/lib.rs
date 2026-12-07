//! m80-flash: the firmware-update guard (`docs/contracts/fw-update/README.md` "Seams" FU-S1), the only code that
//! talks to the keyboard's ROM downloader. Pure parts (the image, the manifest, the rules, the catch's state machine)
//! and the device parts behind traits ([`Flasher`], [`Connector`], [`ports::PortWorld`], [`Clock`]), so every rule is
//! tested against a fake chip ([`fake`], cargo feature `fake`) as `tools/hw` tests its guards against a fake esptool.
//!
//! What it guarantees (each with its tests in `tests/`):
//! * **Only the app slot is written**: [`Session::write`] writes `[APP_OFFSET, APP_OFFSET + len)` of a
//!   [`image::CheckedImage`] that passed [`Session::check`] on the same connection, inside the `factory` partition the
//!   device's own table names (K12), never the bootloader or the table; the boot region's SHA-256 is compared before
//!   (K11) and after (in [`Session::verify`]). There is no erase, eFuse or unbounded write anywhere in the crate.
//! * **The image**: I1–I8 ([`image::check_image`]); its full SHA-256 again immediately before the write; MD5 and a
//!   byte-for-byte read-back after it, one rewrite on a mismatch, then [`Stop::Refused`] (`verify_failed`) and the
//!   chip is left in the downloader ([`Session::leave_in_downloader`]).
//! * **The device**: K5 before the port is opened ([`ports::check_console_serial`]), K6–K13 after the sync.
//! * **Watchdogs off first**: the first command after the sync and chip detection, within
//!   [`timeouts::RESET_TO_WATCHDOGS_OFF`] of the reset ([`Session::start`], [`lp_wdt`]).
//! * **The port guard**: only one `303a:1001` console, opened by the path the same enumeration listed, once; the bus
//!   is listed again before every device operation ([`ports::guarded`]); two consoles are refused.
//! * **The catch**: [`catch::Catch`], a pure state machine over the port listing, and [`catch::catch_once`].
//! * **Nothing reaches a real device by accident**: [`ports::SystemPorts`] and [`EspflashConnector`] refuse every
//!   operation until the process called [`enable_real_devices`], which only the service's `FwEnv::real` does (a test
//!   scans the source tree for it). Tests use [`fake`]; the espflash wrapper is tested against a fake ROM peer on a
//!   pseudo-terminal (`tests/espflash_pty.rs`).
//!
//! How the job drives it (fw-host):
//! 1. `FwEnv::real` calls [`enable_real_devices`] once and holds [`ports::SystemPorts`], [`EspflashConnector`] and
//!    [`SystemClock`]; without that call they refuse everything (a safe failure).
//! 2. `preparing`: [`image::check_image_file`] (or [`image::check_image`] on bytes read with
//!    [`image::read_image_file`]) gives the [`image::CheckedImage`] the job keeps; [`version_key`](image::version_key)
//!    and [`image::split_build`] for I11.
//! 3. `command` / `console` routes: a fresh `ports.list()`, the one console, then
//!    [`ports::connect_console`]`(ports, connector, &entry, Some(mac))` (K5, P3, one open, the reset, the sync); the
//!    catch: [`catch::catch_once_checked`]`(…, Some(mac), …)` (K5 too; [`catch::CatchOutcome::reason_kind`] and
//!    `retryable` for `retry_reason`). Either gives a flasher the connector guards and the reset's instant.
//! 4. [`Session::start`]`(flasher, clock, reset_at)` (watchdogs off first, ≤ 5 s), [`Session::check`] with the
//!    [`Expect`] of the keyboard record (`boot_region_sha256` = [`VENDOR_BOOT_REGION_SHA256`]),
//!    [`Session::read_installed`] and [`image::read_back_manifest`] for the previous image, then
//!    [`Session::write`], [`Session::verify`], [`Session::hard_reset`] — or, after a failed verify,
//!    [`Session::leave_in_downloader`]. A cancel is allowed while [`Session::cancellable`] (then the hard reset).
//! 5. Every refusal's `kind` and every failure's [`FlashError::reason_kind`] / [`Stop::kinds`] is a kind of
//!    ipc.md "Reason kinds" ([`KINDS`]).
#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const APP_OFFSET: u32 = 0x1_0000;
pub const APP_MAX: u32 = 0x50_0000;
pub const BOOT_REGION: std::ops::Range<u32> = 0x2000..0x9000;
pub const FLASH_SIZE: u32 = 8 << 20;
pub const CHIP_ID_ESP32P4: u16 = 0x12;
pub const CONSOLE_VID_PID: (u16, u16) = (0x303A, 0x1001);
pub const LINK_VID_PID: (u16, u16) = (0x303A, 0x4001);
pub const KEYBOARD_VID: u16 = 0x4D57;
/// SHA-256 of the unit's bytes 0x2000..0x9000 (vendor bootloader + partition table, re/FINDINGS.md §9), FU-P2:
/// `cea3704df39ffa60fe9dff9b2466e77b8f25b2665b21cd59df186b5c1c6cf26b`, computed from the unit's two flash read-outs
/// (`third_party/device_dump/`) and equal to the vendor's `bootloader.bin` and `partition-table.bin` padded with 0xFF
/// to 0x8000 and 0x9000 (`third_party/vendor_rom/`).
pub const VENDOR_BOOT_REGION_SHA256: [u8; 32] = [
    0xce, 0xa3, 0x70, 0x4d, 0xf3, 0x9f, 0xfa, 0x60, 0xfe, 0x9d, 0xff, 0x9b, 0x24, 0x66, 0xe7, 0x7b,
    0x8f, 0x25, 0xb2, 0x66, 0x5b, 0x21, 0xcd, 0x59, 0xdf, 0x18, 0x6b, 0x5c, 0x1c, 0x6c, 0xf2, 0x6b,
];
/// Where the partition table sits (inside [`BOOT_REGION`]) and its largest size (ESP-IDF's 0xC00).
pub const PARTITION_TABLE: std::ops::Range<u32> = 0x8000..0x8C00;

/// README "Timeouts" (the ones this crate keeps itself; `fixtures/constants.json` `timeouts_ms`).
pub mod timeouts {
    use std::time::Duration;
    /// "unplugged": polled every 100 ms, at most 120 s.
    pub const UNPLUG_POLL: Duration = Duration::from_millis(100);
    pub const UNPLUG: Duration = Duration::from_secs(120);
    /// After "Plug it in": the enumeration at most every 20 ms, for at most 60 s.
    pub const CATCH_POLL_MAX: Duration = Duration::from_millis(20);
    pub const PLUG_IN: Duration = Duration::from_secs(60);
    /// A5: the reset into the downloader to the watchdogs off.
    pub const RESET_TO_WATCHDOGS_OFF: Duration = Duration::from_secs(5);
    /// The job's stage budgets (enforced by the job; the crate's own commands are bounded by espflash's timeouts).
    pub const CONNECTING: Duration = Duration::from_secs(15);
    pub const CHECKING: Duration = Duration::from_secs(60);
    pub const WRITING: Duration = Duration::from_secs(180);
    pub const VERIFYING: Duration = Duration::from_secs(180);
}

/// The ESP32-P4's RTC (LP) watchdog and super-watchdog registers that the guard writes over the ROM downloader's
/// WRITE_REG right after the sync (README "Watchdogs", A5): esptool 5.6.0's sequence
/// (`esptool/targets/esp32p4.py` lines 137–146 and 255–271, `.venv`). Checked against ESP-IDF v5.5.1
/// (`espressif/idf:v5.5.1`): `components/soc/esp32p4/register/soc/reg_base.h` line 136 (`DR_REG_LP_WDT_BASE` =
/// 0x50116000), `.../soc/lp_wdt_reg.h` lines 18, 160, 172, 183, 219, `components/hal/esp32p4/include/hal/lpwdt_ll.h`
/// lines 28 and 30 (both keys 0x50D83AA1), and against espflash 4.7.0's own table (`Chip::wdt_wprotect`,
/// `Chip::wdt_config0`; a test compares them).
pub mod lp_wdt {
    /// `LP_WDT_CONFIG0_REG`: 0 clears `WDT_EN` (bit 31), every stage and the flash-boot protection (bit 12).
    pub const CONFIG0: u32 = 0x5011_6000;
    /// `LP_WDT_WPROTECT_REG`: [`WKEY`] unlocks CONFIG0, 0 locks it again.
    pub const WPROTECT: u32 = 0x5011_6018;
    /// `LP_WDT_SWD_CONFIG_REG`: the super-watchdog; [`SWD_AUTO_FEED_EN`] makes the hardware feed it.
    pub const SWD_CONFIG: u32 = 0x5011_601C;
    /// `LP_WDT_SWD_WPROTECT_REG`.
    pub const SWD_WPROTECT: u32 = 0x5011_6020;
    /// `LP_WDT_WKEY_VALUE` and `LP_WDT_SWD_WKEY_VALUE` (the same value on the P4).
    pub const WKEY: u32 = 0x50D8_3AA1;
    pub const SWD_AUTO_FEED_EN: u32 = 1 << 18;
}

/// Why something was refused: a kind of ipc.md "Reason kinds" and a detail for the log and `Reason.detail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: &'static str,
    pub detail: String,
}

impl Refusal {
    pub fn new(kind: &'static str, detail: impl Into<String>) -> Refusal {
        Refusal {
            kind,
            detail: detail.into(),
        }
    }
}

/// Every `Reason.kind` this crate produces (a [`Refusal::kind`], [`FlashError::reason_kind`],
/// [`catch::CatchOutcome::reason_kind`]); each is a kind of `fixtures/reason_kinds.json` (a test checks it).
pub const KINDS: &[&str] = &[
    // I1–I10 (image::check_image, Session::check)
    "image_unreadable",
    "image_too_large",
    "image_invalid",
    "image_chip",
    "image_flash_header",
    "image_project",
    "image_version",
    "image_test_build",
    "manifest_missing",
    "manifest_mismatch",
    "image_profile",
    "image_proto",
    "image_revision",
    // K5–K13
    "console_other",
    "device_chip",
    "device_mac",
    "device_revision",
    "device_flash_size",
    "device_security",
    "boot_region",
    "partition_table",
    "installed_stock",
    "installed_unknown",
    // the port, the connection, the verify
    "two_consoles",
    "port_busy",
    "sync_failed",
    "watchdog",
    "lost",
    "write_lost",
    "verify_failed",
    // the catch
    "catch_lost_race",
    "catch_never_appeared",
    "catch_sync_failed",
    "catch_still_plugged",
    "cancelled",
];

static REAL_DEVICES: AtomicBool = AtomicBool::new(false);

/// Lets this process reach the real USB bus and the keyboard's ROM downloader through [`ports::SystemPorts`] and
/// [`EspflashConnector`]; until it is called, both refuse every operation (nothing is listed, opened or sent). A
/// one-way switch for the process. **Only the service's `FwEnv::real` calls it** (`host/crates/m80d`, run by
/// `main.rs`); no test may (`tests/real_devices.rs` scans the host tree for every call).
pub fn enable_real_devices() {
    if !REAL_DEVICES.swap(true, Ordering::SeqCst) {
        tracing::info!("m80-flash: real USB devices enabled for this process");
    }
}

/// Whether [`enable_real_devices`] was called in this process.
pub fn real_devices_enabled() -> bool {
    REAL_DEVICES.load(Ordering::SeqCst)
}

pub(crate) fn require_real_devices(what: &str) -> std::io::Result<()> {
    if real_devices_enabled() {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "refused to {what}: real devices are not enabled in this process (only the service's FwEnv::real \
                 enables them; tests use m80_flash::fake)"
            ),
        ))
    }
}

/// Lower-case hex of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The 12 lower-case hex digits of a MAC written with or without `:` or `-` separators (`A1:B2:C3:D4:E5:F6`,
/// `a1b2c3d4e5f6`); None for anything else (README "Who the keyboard is", K5, K7).
pub fn normal_mac(s: &str) -> Option<String> {
    let h: String = s.chars().filter(|&c| c != ':' && c != '-').collect();
    (h.len() == 12 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

pub mod catch;
pub mod image;
pub mod partition;
pub mod ports;

mod esp;
mod session;

pub use session::Session;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipInfo {
    pub chip: String,
    pub revision: u16,
    pub mac: String,
    pub flash_size: u32,
}

impl ChipInfo {
    /// [`ChipInfo::revision`] when the chip's revision could not be read (K8 refuses it: espflash would pick the
    /// rev-3 flasher stub, research §3, so no stub is loaded either).
    pub const REVISION_UNKNOWN: u16 = u16::MAX;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityInfo {
    pub flags: u32,
    pub flash_crypt_cnt: u32,
    pub chip_id: Option<u16>,
}

/// A failure of the device or the connection (not a refusal). [`FlashError::Other`] messages of the failures the
/// job tells apart start with their reason kind and a colon (`sync_failed: …`, `watchdog: …`, `port_busy: …`,
/// `two_consoles: …`); [`FlashError::reason_kind`] reads them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlashError {
    #[error("connection lost: {0}")]
    Lost(String),
    #[error("{0}")]
    Other(String),
}

/// The reason kinds a [`FlashError::Other`] message may start with.
const TAGGED: [&str; 4] = ["sync_failed", "watchdog", "port_busy", "two_consoles"];

impl FlashError {
    /// An [`FlashError::Other`] whose message starts with `kind:`, one of the kinds [`FlashError::reason_kind`] knows.
    pub(crate) fn tagged(kind: &'static str, detail: impl std::fmt::Display) -> FlashError {
        debug_assert!(TAGGED.contains(&kind));
        FlashError::Other(format!("{kind}: {detail}"))
    }

    /// The ipc.md "Reason kind" of this failure: `write_lost` once the write began (`while_writing`, stages
    /// `writing` and `verifying`); before it `sync_failed`, `watchdog`, `port_busy` or `two_consoles` when the
    /// message says so, else `lost`.
    pub fn reason_kind(&self, while_writing: bool) -> &'static str {
        if while_writing {
            return "write_lost";
        }
        match self {
            FlashError::Lost(_) => "lost",
            FlashError::Other(m) => TAGGED
                .iter()
                .find(|k| {
                    m.strip_prefix(**k)
                        .is_some_and(|rest| rest.starts_with(':'))
                })
                .copied()
                .unwrap_or("lost"),
        }
    }
}

pub type Progress<'a> = &'a mut dyn FnMut(u64, u64);

/// The narrow device interface (what espflash gives, research §3). Implemented by the espflash wrapper and the
/// fake. Never exposes erase, eFuse, or an unbounded write: `write_region` is called by `Session` only.
pub trait Flasher: Send + std::fmt::Debug {
    fn watchdogs_off(&mut self) -> Result<(), FlashError>;
    fn chip(&mut self) -> Result<ChipInfo, FlashError>;
    fn security(&mut self) -> Result<SecurityInfo, FlashError>;
    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError>;
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError>;
    fn write_region(
        &mut self,
        addr: u32,
        data: &[u8],
        progress: Progress<'_>,
    ) -> Result<(), FlashError>;
    fn hard_reset(&mut self) -> Result<(), FlashError>;
}

/// Resets a just-opened console into the downloader, syncs, loads the stub (refusing an unknown revision).
pub trait Connector: Send + Sync + std::fmt::Debug {
    fn connect(&self, port: Box<dyn ports::ConsolePort>) -> Result<Box<dyn Flasher>, FlashError>;
    /// [`Connector::connect`], also saying when the reset into the downloader reached the port (None: unknown). The
    /// catch reports that moment ([`catch::CatchEvent::ResetSent`]) and the job may pass it to [`Session::start`].
    /// A [`FlashError::Lost`] means the reset never reached the chip (the console was gone: the catch's lost race);
    /// any other error came after it.
    fn connect_at(
        &self,
        port: Box<dyn ports::ConsolePort>,
    ) -> Result<(Box<dyn Flasher>, Option<std::time::Instant>), FlashError> {
        self.connect(port).map(|f| (f, None))
    }
}

/// espflash 4.7.0 (`default-features = false, features = ["serialport"]`), `ResetAfterOperation::NoResetNoStub`.
/// Accepts only a console opened by [`ports::SystemPorts`] in a process that called [`enable_real_devices`] (and,
/// with the `fake` feature on Unix, the pseudo-terminal console of `fake::pty_console`); see `src/esp.rs`.
#[derive(Debug, Default)]
pub struct EspflashConnector;

/// Time for the catch and the timeouts; tests use a fake clock.
pub trait Clock: Send + Sync + std::fmt::Debug {
    fn now(&self) -> std::time::Instant;
    fn sleep(&self, d: std::time::Duration);
}

/// The real clock (`Instant::now`, `thread::sleep`), for the service's `FwEnv::real`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> std::time::Instant {
        std::time::Instant::now()
    }
    fn sleep(&self, d: std::time::Duration) {
        std::thread::sleep(d);
    }
}

/// What the job expects of the chip (A3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expect {
    pub mac: String,
    pub revision: Option<u16>,
    pub boot_region_sha256: [u8; 32],
    pub allow_unknown_app: bool,
}
/// What the checks found (for the keyboard record and the log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceReport {
    pub chip: ChipInfo,
    pub security: SecurityInfo,
    pub boot_region_sha256: [u8; 32],
    pub factory: (u32, u32),
    pub installed: Option<image::AppDesc>,
}
#[derive(Debug)]
pub enum Stop {
    Refused(Vec<Refusal>),
    Failed(FlashError),
}

impl From<FlashError> for Stop {
    fn from(e: FlashError) -> Stop {
        Stop::Failed(e)
    }
}

impl Stop {
    /// The reason kinds of this stop, in order (every refusal's, or the failure's).
    pub fn kinds(&self, while_writing: bool) -> Vec<&'static str> {
        match self {
            Stop::Refused(r) => r.iter().map(|r| r.kind).collect(),
            Stop::Failed(e) => vec![e.reason_kind(while_writing)],
        }
    }
}

// Behind the cargo feature `fake` (m80d's tests enable it): an 8 MB flash, registers, faults (its own docs).
#[cfg(feature = "fake")]
pub mod fake;
