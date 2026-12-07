//! [`EspflashConnector`]: espflash 4.7.0 as a library on the console [`SystemPorts`] opened (README A1, research §3).
//!
//! The sequence, all on the one handle (P3; espflash opens no port itself, `Connection::new` takes ours):
//! 1. the USB-Serial-JTAG reset into the downloader (esptool's `USBJTAGSerialReset`, the same as espflash's
//!    `UsbJtagSerialReset`: idle, IO0, reset with DTR off and RTS on, release; 100 ms apart), done here on the port
//!    so the moment the reset reaches it is known (the catch's latency) and a failure before it is a lost race;
//! 2. `Connection::begin` with `ResetBeforeOperation::NoReset` (SYNC only, no second reset),
//!    `ResetAfterOperation::NoResetNoStub` (espflash never resets on its own);
//! 3. GET_SECURITY_INFO (esptool's own chip detection, before anything else), and on chip id 18 **the watchdogs off**:
//!    [`super::lp_wdt`], esptool 5.6.0's `disable_watchdogs` — before any eFuse read, the stub or a flash command;
//!    later than 5 s after the reset, the attempt ends (`watchdog`) with a hard reset;
//! 4. the revision from the eFuse; `Flasher::try_connect` (SYNC again, the chip, the revision, the flasher stub
//!    espflash picks by the revision — `esp32p4rc1` for v1.3, the one esptool 5.6.0 ran on the unit — and the SPI
//!    flash detect). An unreadable revision loads no stub (espflash would pick the rev-3 one): the chip reports
//!    [`ChipInfo::REVISION_UNKNOWN`], K8 refuses, and the flash operations are refused here too;
//! 5. a chip that is not an ESP32-P4 gets no register write and no stub: only its identity, for K6 to refuse (an
//!    unreadable revision likewise keeps the ROM only, after the watchdogs went off).
//!
//! Reads use the stub's READ_FLASH in memory (espflash's `read_flash` writes a file); writes `write_bin_to_flash`
//! (compressed by the stub, sector erase as it goes; espflash's own verify off — [`super::Session::verify`] does it);
//! MD5 `checksum_md5`; the hard reset espflash's USB-JTAG `reset_after_flash`. There is no erase, eFuse or other call.
//!
//! **Verified only against the fake ROM peer on a pseudo-terminal** (`tests/espflash_pty.rs`), where the reset lines
//! are simulated ([`Lines::Pty`]); the line toggles themselves, the timing and every answer of the real ROM and stub
//! are unverified until the owner's checklist (FU-H1 to FU-H4). Windows: written for `COMPort` through the same
//! `SerialPort` trait; not compiled here.
use super::ports::{self, PortEntry, SystemConsole, SystemPorts};
use super::{
    lp_wdt, ChipInfo, Connector, EspflashConnector, FlashError, Flasher, Progress, SecurityInfo,
    CHIP_ID_ESP32P4, CONSOLE_VID_PID,
};
use espflash::command::{Command, CommandType};
use espflash::connection::{Connection, Port, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::Flasher as EspFlasher;
use espflash::target::{Chip, ProgressCallbacks};
use serialport::{SerialPort, UsbPortInfo};
use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How the reset lines are driven: the real DTR/RTS of the USB-Serial-JTAG, or (tests) the fake peer told.
#[derive(Debug)]
pub(crate) enum Lines {
    Usb,
    #[cfg(all(unix, feature = "fake"))]
    Pty(crate::fake::PtyLines),
}

impl Lines {
    /// The reset into the downloader; Ok(the instant the reset state reached the port). A failure before that is
    /// [`FlashError::Lost`] (nothing reached the chip), after it `sync_failed` (the chip may be held or started).
    fn reset_into_downloader(&self, port: &mut Port) -> Result<Instant, FlashError> {
        match self {
            Lines::Usb => {
                let rts = |v: bool| move |p: &mut Port| p.write_request_to_send(v);
                let dtr = |v: bool| move |p: &mut Port| p.write_data_terminal_ready(v);
                let lost = |e: serialport::Error| {
                    FlashError::Lost(format!("the console went before the reset reached it: {e}"))
                };
                // idle
                rts(false)(port).map_err(lost)?;
                dtr(false)(port).map_err(lost)?;
                std::thread::sleep(Duration::from_millis(100));
                // IO0
                dtr(true)(port).map_err(lost)?;
                rts(false)(port).map_err(lost)?;
                std::thread::sleep(Duration::from_millis(100));
                // reset: through (1, 1), not (0, 0); RTS again, as Windows propagates DTR only on an RTS change
                rts(true)(port).map_err(lost)?;
                dtr(false)(port).map_err(lost)?;
                rts(true)(port).map_err(lost)?;
                let at = Instant::now();
                std::thread::sleep(Duration::from_millis(100));
                let held = |e: serialport::Error| {
                    FlashError::tagged(
                        "sync_failed",
                        format!("the reset was sent but not released: {e}"),
                    )
                };
                dtr(false)(port).map_err(held)?;
                rts(false)(port).map_err(held)?;
                Ok(at)
            }
            #[cfg(all(unix, feature = "fake"))]
            Lines::Pty(l) => {
                l.push("reset_into_downloader");
                Ok(Instant::now())
            }
        }
    }

    /// Leaves the downloader: espflash's USB-JTAG hard reset (`reset_after_flash`: DTR off, RTS pulse).
    fn hard_reset(&self, conn: &mut Connection) -> Result<(), FlashError> {
        match self {
            Lines::Usb => conn.reset().map_err(map_err),
            #[cfg(all(unix, feature = "fake"))]
            Lines::Pty(l) => {
                let _ = conn;
                l.push("hard_reset");
                Ok(())
            }
        }
    }
}

/// An espflash error and its causes, on one line.
fn describe(e: &espflash::Error) -> String {
    let mut s = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(c) = src {
        s.push_str(": ");
        s.push_str(&c.to_string());
        src = c.source();
    }
    s
}

/// An espflash error as a [`FlashError`]: the port or the connection failing (espflash folds I/O errors and
/// timeouts into `Connection` and `Flashing`) is `Lost`, anything else (a ROM error status, a bad answer) `Other`.
fn map_err(e: espflash::Error) -> FlashError {
    match e {
        espflash::Error::Connection(_) | espflash::Error::Flashing(_) => {
            FlashError::Lost(describe(&e))
        }
        other => FlashError::Other(describe(&other)),
    }
}

impl Connector for EspflashConnector {
    fn connect(&self, port: Box<dyn ports::ConsolePort>) -> Result<Box<dyn Flasher>, FlashError> {
        self.connect_at(port).map(|(f, _)| f)
    }

    fn connect_at(
        &self,
        port: Box<dyn ports::ConsolePort>,
    ) -> Result<(Box<dyn Flasher>, Option<Instant>), FlashError> {
        let any: Box<dyn Any> = port;
        let any = match any.downcast::<SystemConsole>() {
            Ok(console) => {
                super::require_real_devices("connect to the ROM downloader")
                    .map_err(|e| FlashError::Other(e.to_string()))?;
                let SystemConsole { entry, port } = *console;
                let (flasher, at) = connect_wire(port, entry.clone(), Lines::Usb)?;
                // The guard lists the bus again before every operation (README P3, P6).
                let guarded = ports::guarded(Box::new(flasher), Arc::new(SystemPorts), entry);
                return Ok((guarded, Some(at)));
            }
            Err(any) => any,
        };
        connect_other(any)
    }
}

#[cfg(all(unix, feature = "fake"))]
fn connect_other(any: Box<dyn Any>) -> Result<(Box<dyn Flasher>, Option<Instant>), FlashError> {
    match any.downcast::<crate::fake::PtyConsole>() {
        Ok(p) => {
            let crate::fake::PtyConsole {
                slave,
                entry,
                lines,
            } = *p;
            let (flasher, at) = connect_wire(slave, entry, Lines::Pty(lines))?;
            Ok((Box::new(flasher), Some(at)))
        }
        Err(_) => Err(refused_port()),
    }
}

#[cfg(not(all(unix, feature = "fake")))]
fn connect_other(_any: Box<dyn Any>) -> Result<(Box<dyn Flasher>, Option<Instant>), FlashError> {
    Err(refused_port())
}

fn refused_port() -> FlashError {
    FlashError::Other(
        "refused: the console was not opened by SystemPorts (the only consoles EspflashConnector takes)".into(),
    )
}

/// Steps 1–5 of the module docs on an opened port.
fn connect_wire(
    mut port: Port,
    entry: PortEntry,
    lines: Lines,
) -> Result<(EspflashFlasher, Instant), FlashError> {
    let t_open = Instant::now();
    let reset_at = lines.reset_into_downloader(&mut port)?;
    tracing::info!(
        path = %entry.path, serial = ?entry.serial,
        reset_ms_after_open = reset_at.saturating_duration_since(t_open).as_millis() as u64,
        "m80-flash: reset into the downloader"
    );
    let info = UsbPortInfo {
        vid: CONSOLE_VID_PID.0,
        pid: CONSOLE_VID_PID.1,
        serial_number: entry.serial.clone(),
        manufacturer: None,
        product: entry.product.clone(),
    };
    let mut conn = Connection::new(
        port,
        info,
        ResetAfterOperation::NoResetNoStub,
        ResetBeforeOperation::NoReset,
        115_200,
    );
    conn.begin()
        .map_err(|e| FlashError::tagged("sync_failed", format!("{e} ({e:?})")))?;
    conn.set_timeout(Duration::from_secs(3)).map_err(map_err)?;
    tracing::info!(
        after_reset_ms = reset_at.elapsed().as_millis() as u64,
        "m80-flash: synced"
    );
    let security = conn.security_info(false).map_err(map_err);
    let chip_id = security.as_ref().ok().and_then(|s| s.chip_id);
    if chip_id != Some(u32::from(CHIP_ID_ESP32P4)) {
        tracing::warn!(chip_id = ?chip_id, "m80-flash: not an ESP32-P4: no register write, no stub");
        let chip = chip_id
            .and_then(|id| u16::try_from(id).ok())
            .and_then(|id| Chip::try_from(id).ok());
        return Ok((
            EspflashFlasher {
                state: EspState::Identity {
                    conn,
                    chip,
                    security: security.ok(),
                },
                lines,
                revision: None,
            },
            reset_at,
        ));
    }
    // A5: the watchdogs off first.
    let off = disable_watchdogs(&mut conn);
    let after = reset_at.elapsed();
    if let Err(e) = off {
        let _ = lines.hard_reset(&mut conn);
        return Err(e);
    }
    if after > super::timeouts::RESET_TO_WATCHDOGS_OFF {
        let _ = lines.hard_reset(&mut conn);
        return Err(FlashError::tagged(
            "watchdog",
            format!(
                "the watchdogs went off {} ms after the reset",
                after.as_millis()
            ),
        ));
    }
    tracing::info!(
        after_reset_ms = after.as_millis() as u64,
        "m80-flash: watchdogs off (RTC WDT disabled, super-watchdog auto-feed on)"
    );
    let revision = Chip::Esp32p4
        .revision(&mut conn)
        .ok()
        .map(|(major, minor)| major * 100 + minor)
        .and_then(|r| u16::try_from(r).ok());
    let Some(rev) = revision else {
        // espflash would load the rev-3 stub (and its ESP32-P4 flash power-on step fails without the revision):
        // no stub, the identity only; K8 refuses (README K8, research §3).
        tracing::warn!("m80-flash: the chip revision cannot be read: no flasher stub");
        return Ok((
            EspflashFlasher {
                state: EspState::Identity {
                    conn,
                    chip: Some(Chip::Esp32p4),
                    security: security.ok(),
                },
                lines,
                revision: None,
            },
            reset_at,
        ));
    };
    tracing::info!(
        revision = rev,
        stub = stub_name(revision),
        "m80-flash: loading the flasher stub"
    );
    match EspFlasher::try_connect(conn, true, false, false, Some(Chip::Esp32p4), None) {
        Ok(flasher) => {
            tracing::info!(
                revision = ?revision, stub = stub_name(revision),
                "m80-flash: connected (espflash 4.7.0)"
            );
            Ok((
                EspflashFlasher {
                    state: EspState::Ready(Box::new(flasher)),
                    lines,
                    revision,
                },
                reset_at,
            ))
        }
        Err(b) => {
            let (e, mut conn) = *b;
            let _ = lines.hard_reset(&mut conn);
            Err(map_err(e))
        }
    }
}

/// The flasher stub espflash uploads for this revision (`flasher/stubs.rs` `get_with_rev`).
pub(crate) fn stub_name(revision: Option<u16>) -> &'static str {
    match revision {
        None => "none (the revision is unknown: ROM only)",
        Some(r) if r < 300 => "esp32p4rc1 (esp-flasher-stub v1.4.1, chip revisions below v3.0)",
        Some(_) => "esp32p4 (esp-flasher-stub v1.4.1, chip revision v3.0 and later)",
    }
}

/// esptool 5.6.0's `ESP32P4ROM.disable_watchdogs` (`esp32p4.py` 255–271): the RTC watchdog off, the super-watchdog
/// fed by the hardware.
pub(crate) fn disable_watchdogs(conn: &mut Connection) -> Result<(), FlashError> {
    conn.write_reg(lp_wdt::WPROTECT, lp_wdt::WKEY, None)
        .map_err(map_err)?;
    conn.write_reg(lp_wdt::CONFIG0, 0, None).map_err(map_err)?;
    conn.write_reg(lp_wdt::WPROTECT, 0, None).map_err(map_err)?;
    conn.write_reg(lp_wdt::SWD_WPROTECT, lp_wdt::WKEY, None)
        .map_err(map_err)?;
    let swd = conn.read_reg(lp_wdt::SWD_CONFIG).map_err(map_err)?;
    conn.write_reg(lp_wdt::SWD_CONFIG, swd | lp_wdt::SWD_AUTO_FEED_EN, None)
        .map_err(map_err)?;
    conn.write_reg(lp_wdt::SWD_WPROTECT, 0, None)
        .map_err(map_err)?;
    Ok(())
}

#[derive(Debug)]
enum EspState {
    /// An ESP32-P4 of a known revision behind espflash's `Flasher`, with the flasher stub.
    Ready(Box<EspFlasher>),
    /// The ROM only, for the identity checks to refuse: another chip (no register write at all), or an ESP32-P4 whose
    /// revision cannot be read (its watchdogs off, no stub).
    Identity {
        conn: Connection,
        chip: Option<Chip>,
        security: Option<espflash::connection::SecurityInfo>,
    },
}

/// The [`Flasher`] over espflash.
#[derive(Debug)]
pub(crate) struct EspflashFlasher {
    state: EspState,
    lines: Lines,
    revision: Option<u16>,
}

/// The stub's READ_FLASH packet size and window (espflash's and esptool's defaults).
const READ_BLOCK: u32 = 0x1000;
const READ_IN_FLIGHT: u32 = 64;

fn security_of(s: &espflash::connection::SecurityInfo) -> SecurityInfo {
    SecurityInfo {
        flags: s.flags,
        flash_crypt_cnt: u32::from(s.flash_crypt_cnt),
        chip_id: s.chip_id.and_then(|id| u16::try_from(id).ok()),
    }
}

impl EspflashFlasher {
    /// The espflash flasher, when it may touch the flash (an ESP32-P4 with the stub loaded).
    fn with_stub(&mut self) -> Result<&mut EspFlasher, FlashError> {
        match &mut self.state {
            EspState::Ready(f) if self.revision.is_some() => Ok(f),
            _ => Err(FlashError::Other(
                "refused: no flasher stub (another chip, or its revision is unknown)".into(),
            )),
        }
    }
}

/// espflash's progress (chunks of the compressed stream) as bytes of the image.
struct ProgressBytes<'a, 'b> {
    total: u64,
    chunks: usize,
    progress: &'a mut Progress<'b>,
}

impl ProgressCallbacks for ProgressBytes<'_, '_> {
    fn init(&mut self, _addr: u32, total: usize) {
        self.chunks = total.max(1);
        (self.progress)(0, self.total);
    }
    fn update(&mut self, current: usize) {
        let done = (self.total * current as u64 / self.chunks as u64).min(self.total);
        (self.progress)(done, self.total);
    }
    fn verifying(&mut self) {}
    fn finish(&mut self, _skipped: bool) {
        (self.progress)(self.total, self.total);
    }
}

/// The stub's READ_FLASH into memory: the command, then `size` bytes in packets the host acknowledges with the count
/// received so far, then the MD5 of what was sent (compared).
fn read_flash(
    conn: &mut Connection,
    addr: u32,
    len: u32,
    progress: Progress<'_>,
) -> Result<Vec<u8>, FlashError> {
    conn.with_timeout(CommandType::ReadFlash.timeout(), |c| {
        c.command(Command::ReadFlash {
            offset: addr,
            size: len,
            block_size: READ_BLOCK,
            max_in_flight: READ_IN_FLIGHT,
        })
    })
    .map_err(map_err)?;
    let mut data = Vec::with_capacity(len as usize);
    while data.len() < len as usize {
        let chunk: Vec<u8> = match conn.read_flash_response().map_err(map_err)? {
            Some(r) => r.value.try_into().map_err(map_err)?,
            None => return Err(FlashError::Lost("READ_FLASH: no data".into())),
        };
        data.extend_from_slice(&chunk);
        if data.len() < len as usize && chunk.len() < READ_BLOCK as usize {
            return Err(FlashError::Other(format!(
                "READ_FLASH: a short packet of {} bytes",
                chunk.len()
            )));
        }
        conn.write_raw(data.len() as u32).map_err(map_err)?;
        progress(data.len().min(len as usize) as u64, u64::from(len));
    }
    if data.len() > len as usize {
        return Err(FlashError::Other(format!(
            "READ_FLASH: {} bytes for {len}",
            data.len()
        )));
    }
    let digest: Vec<u8> = match conn.read_flash_response().map_err(map_err)? {
        Some(r) => r.value.try_into().map_err(map_err)?,
        None => return Err(FlashError::Lost("READ_FLASH: no digest".into())),
    };
    let md5: [u8; 16] = <md5::Md5 as md5::Digest>::digest(&data).into();
    if digest.as_slice() != md5 {
        return Err(FlashError::Other(format!(
            "READ_FLASH: the stub's MD5 {} is not the data's {}",
            super::hex(&digest),
            super::hex(&md5)
        )));
    }
    Ok(data)
}

impl Flasher for EspflashFlasher {
    fn watchdogs_off(&mut self) -> Result<(), FlashError> {
        match &mut self.state {
            EspState::Ready(f) => disable_watchdogs(f.connection()),
            EspState::Identity {
                conn,
                chip: Some(Chip::Esp32p4),
                ..
            } => disable_watchdogs(conn),
            // another chip gets no register write; the check refuses it (K6) and nothing is written
            EspState::Identity { .. } => Ok(()),
        }
    }

    fn chip(&mut self) -> Result<ChipInfo, FlashError> {
        let revision = self.revision.unwrap_or(ChipInfo::REVISION_UNKNOWN);
        match &mut self.state {
            EspState::Ready(f) => {
                let info = f.device_info().map_err(map_err)?;
                Ok(ChipInfo {
                    chip: "ESP32-P4".into(),
                    revision,
                    mac: info.mac_address.unwrap_or_default(),
                    flash_size: info.flash_size.size(),
                })
            }
            EspState::Identity { conn, chip, .. } => {
                // the flash size is not probed without the stub: 0 (K9 refuses it too)
                let (name, revision, mac) = match chip {
                    Some(Chip::Esp32p4) => (
                        "ESP32-P4".to_string(),
                        ChipInfo::REVISION_UNKNOWN,
                        Chip::Esp32p4.mac_address(conn).unwrap_or_default(),
                    ),
                    Some(c) => (
                        c.to_string(),
                        c.revision(conn)
                            .ok()
                            .and_then(|(a, b)| u16::try_from(a * 100 + b).ok())
                            .unwrap_or(ChipInfo::REVISION_UNKNOWN),
                        c.mac_address(conn).unwrap_or_default(),
                    ),
                    None => ("unknown".into(), ChipInfo::REVISION_UNKNOWN, String::new()),
                };
                Ok(ChipInfo {
                    chip: name,
                    revision,
                    mac,
                    flash_size: 0,
                })
            }
        }
    }

    fn security(&mut self) -> Result<SecurityInfo, FlashError> {
        match &mut self.state {
            EspState::Ready(f) => f.security_info().map(|s| security_of(&s)).map_err(map_err),
            EspState::Identity { security, .. } => security
                .as_ref()
                .map(security_of)
                .ok_or_else(|| FlashError::Other("no security info from this chip".into())),
        }
    }

    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError> {
        let f = self.with_stub()?;
        read_flash(f.connection(), addr, len, progress)
    }

    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
        let f = self.with_stub()?;
        f.checksum_md5(addr, len)
            .map(u128::to_be_bytes)
            .map_err(map_err)
    }

    fn write_region(
        &mut self,
        addr: u32,
        data: &[u8],
        mut progress: Progress<'_>,
    ) -> Result<(), FlashError> {
        let f = self.with_stub()?;
        let mut cb = ProgressBytes {
            total: data.len() as u64,
            chunks: 1,
            progress: &mut progress,
        };
        f.write_bin_to_flash(addr, data, &mut cb).map_err(map_err)
    }

    fn hard_reset(&mut self) -> Result<(), FlashError> {
        let conn = match &mut self.state {
            EspState::Ready(f) => f.connection(),
            EspState::Identity { conn, .. } => conn,
        };
        self.lines.hard_reset(conn)
    }
}
