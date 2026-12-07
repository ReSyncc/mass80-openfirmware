//! The USB world (README "Port ownership and the same-name hazard", P1–P6): what is on the bus, the one console the
//! guard may open, and the re-check before every device operation. On macOS the console (`303a:1001`) and m80fw's link
//! port (`303a:4001`) are the same device name a second apart, so a console is identified by the enumeration that
//! lists it at the moment of opening, never by a remembered name, and opened once (P3).
use super::{
    Connector, FlashError, Flasher, Progress, Refusal, Stop, CONSOLE_VID_PID, KEYBOARD_VID,
};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortEntry {
    pub path: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub serial: Option<String>,
    pub product: Option<String>,
}
impl PortEntry {
    /// `vid:pid` is exactly this pair.
    pub(crate) fn is(&self, (vid, pid): (u16, u16)) -> bool {
        self.vid == Some(vid) && self.pid == Some(pid)
    }
    /// The chip's USB-Serial-JTAG console (303a:1001), the only port the guard opens.
    pub fn is_console(&self) -> bool {
        self.is(CONSOLE_VID_PID)
    }
    /// The 12 hex digits of the USB serial number when it is a MAC (with or without separators; FU-H11).
    pub fn serial_mac(&self) -> Option<String> {
        self.serial.as_deref().and_then(super::normal_mac)
    }
    fn tag(&self) -> String {
        match (self.vid, self.pid) {
            (Some(v), Some(p)) => format!("{} {v:04x}:{p:04x}", self.path),
            _ => format!("{} (not a USB device)", self.path),
        }
    }
}
/// An opened console, consumed by `Connector::connect`. Opaque. (`Any`, so that [`super::EspflashConnector`] takes
/// only the consoles [`SystemPorts`] opened.)
pub trait ConsolePort: Send + std::fmt::Debug + std::any::Any {}
/// The USB world. `list` never opens a port; `open_console` opens exactly `entry.path`, once, and refuses an
/// entry that is not 303a:1001 (P3, P4).
pub trait PortWorld: Send + Sync + std::fmt::Debug {
    fn list(&self) -> std::io::Result<Vec<PortEntry>>;
    fn open_console(&self, entry: &PortEntry) -> std::io::Result<Box<dyn ConsolePort>>;
}

/// serialport 4.10.1 for the serial ports, nusb 0.2.9 for the key-matrix controller (`4d57:*`, not a serial port).
/// Every operation is refused until [`super::enable_real_devices`] (only the service's `FwEnv::real` calls it).
/// * `list`: the serial ports with their USB ids (on macOS only the `/dev/cu.*` call-out device of each: serialport
///   also lists its `/dev/tty.*` twin, which would read as two consoles), then every USB device of vendor `4d57`
///   as `usb:4d57:<pid>@<bus>-<port chain>`. Opens nothing; needs no privilege (IOKit registry, sysfs, SetupAPI).
/// * `open_console`: only a `303a:1001` entry that the enumeration lists at that path with that serial right now;
///   opened exclusively (TIOCEXCL and flock on Unix; a COM port is exclusive on Windows), DTR/RTS as the OS leaves
///   them. A failed open of a console that is still listed is `ResourceBusy` (`port_busy`: another program holds
///   it; Windows folds `ERROR_ACCESS_DENIED` into "no device", so the listing decides), else `NotFound` (`lost`).
#[derive(Debug, Default)]
pub struct SystemPorts;

/// The opened console of [`SystemPorts`]: the port and the entry it was opened as.
#[derive(Debug)]
pub(crate) struct SystemConsole {
    pub(crate) entry: PortEntry,
    pub(crate) port: espflash::connection::Port,
}
impl ConsolePort for SystemConsole {}

/// A serial-port listing as the guard reads it: on macOS (`macos`) the `/dev/tty.*` dial-in twin of every
/// `/dev/cu.*` call-out device is dropped (serialport lists both; pyserial and `tools/hw` list only the call-out
/// device, the fixtures' `/dev/cu.usbmodem21401`).
pub fn serial_listing(raw: Vec<PortEntry>, macos: bool) -> Vec<PortEntry> {
    if !macos {
        return raw;
    }
    raw.into_iter()
        .filter(|e| !e.path.starts_with("/dev/tty."))
        .collect()
}

fn system_serial_ports() -> std::io::Result<Vec<PortEntry>> {
    let ports = serialport::available_ports().map_err(std::io::Error::other)?;
    let raw = ports
        .into_iter()
        .map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) => PortEntry {
                path: p.port_name,
                vid: Some(u.vid),
                pid: Some(u.pid),
                serial: u.serial_number,
                product: u.product,
            },
            _ => PortEntry {
                path: p.port_name,
                vid: None,
                pid: None,
                serial: None,
                product: None,
            },
        })
        .collect();
    Ok(serial_listing(raw, cfg!(target_os = "macos")))
}

/// The USB devices of the keyboard's vendor (the key-matrix controller), never opened.
fn keyboard_usb_devices() -> std::io::Result<Vec<PortEntry>> {
    use nusb::MaybeFuture;
    let devices = nusb::list_devices().wait().map_err(std::io::Error::other)?;
    Ok(devices
        .filter(|d| d.vendor_id() == KEYBOARD_VID)
        .map(|d| PortEntry {
            path: format!(
                "usb:{:04x}:{:04x}@{}",
                d.vendor_id(),
                d.product_id(),
                usb_location(&d)
            ),
            vid: Some(d.vendor_id()),
            pid: Some(d.product_id()),
            serial: d.serial_number().map(Into::into),
            product: d.product_string().map(Into::into),
        })
        .collect())
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn usb_location(d: &nusb::DeviceInfo) -> String {
    let chain: Vec<String> = d.port_chain().iter().map(u8::to_string).collect();
    format!("{}-{}", d.bus_id(), chain.join("."))
}
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn usb_location(_d: &nusb::DeviceInfo) -> String {
    "?".into()
}

impl PortWorld for SystemPorts {
    fn list(&self) -> std::io::Result<Vec<PortEntry>> {
        super::require_real_devices("list the USB ports")?;
        let mut out = system_serial_ports()?;
        out.extend(keyboard_usb_devices()?);
        Ok(out)
    }
    fn open_console(&self, entry: &PortEntry) -> std::io::Result<Box<dyn ConsolePort>> {
        use std::io::{Error, ErrorKind};
        if !entry.is_console() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("refused: {} is not a 303a:1001 console", entry.tag()),
            ));
        }
        super::require_real_devices(&format!("open {}", entry.path))?;
        let listed_now = |l: &[PortEntry]| {
            l.iter()
                .any(|e| e.path == entry.path && e.is_console() && e.serial == entry.serial)
        };
        if !listed_now(&system_serial_ports()?) {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!("{} is not listed as that 303a:1001 console now", entry.path),
            ));
        }
        match serialport::new(&entry.path, 115_200)
            .timeout(std::time::Duration::from_secs(3))
            .open_native()
        {
            Ok(port) => {
                tracing::info!(path = %entry.path, serial = ?entry.serial, "m80-flash: opened the console");
                Ok(Box::new(SystemConsole {
                    entry: entry.clone(),
                    port,
                }))
            }
            Err(e) => {
                let still = system_serial_ports()
                    .map(|l| listed_now(&l))
                    .unwrap_or(false);
                let kind = if still {
                    ErrorKind::ResourceBusy
                } else {
                    ErrorKind::NotFound
                };
                Err(Error::new(kind, format!("cannot open {}: {e}", entry.path)))
            }
        }
    }
}

/// The consoles (303a:1001) of a listing.
pub fn consoles(listing: &[PortEntry]) -> Vec<&PortEntry> {
    listing.iter().filter(|e| e.is_console()).collect()
}

/// K5 (README "The keyboard"): the console's USB serial number, when it is 12 hex digits (with or without
/// separators), equals `expected_mac`; a serial that is absent or not a MAC skips the check. Made before the port is
/// opened: a refusal opens nothing.
pub fn check_console_serial(entry: &PortEntry, expected_mac: &str) -> Result<(), Refusal> {
    match (entry.serial_mac(), super::normal_mac(expected_mac)) {
        (Some(got), Some(want)) if got != want => Err(Refusal::new(
            "console_other",
            format!(
                "the console {} has serial {}, the keyboard is {want}",
                entry.path,
                entry.serial.as_deref().unwrap_or("")
            ),
        )),
        _ => Ok(()),
    }
}

/// How a failed [`PortWorld::open_console`] reads as a reason kind: `port_busy` when the console is still listed
/// (`ResourceBusy`), else `lost`.
pub fn open_error_kind(e: &std::io::Error) -> &'static str {
    if e.kind() == std::io::ErrorKind::ResourceBusy {
        "port_busy"
    } else {
        "lost"
    }
}

/// The port guard on a fresh listing (P3, P4, P6): the console that was opened (`entry`) is still listed at its
/// path, as `303a:1001`, with its serial (else [`FlashError::Lost`]: it left the bus, or the name is another device's
/// now — the chip left the downloader); with `strict`, it is also the only console on the bus (else `two_consoles`).
pub fn recheck(listing: &[PortEntry], entry: &PortEntry, strict: bool) -> Result<(), FlashError> {
    let at_path: Vec<&PortEntry> = listing.iter().filter(|e| e.path == entry.path).collect();
    if !at_path
        .iter()
        .any(|e| e.is_console() && e.serial == entry.serial)
    {
        return Err(FlashError::Lost(match at_path.first() {
            Some(e) if e.is_console() => format!(
                "the console at {} has another serial now ({:?}, opened as {:?})",
                entry.path, e.serial, entry.serial
            ),
            Some(e) => format!(
                "{} is {} now, not the console that was opened: the chip left the downloader",
                entry.path,
                e.tag()
            ),
            None => format!("the console {} left the bus", entry.path),
        }));
    }
    let n = consoles(listing).len();
    if strict && n > 1 {
        return Err(FlashError::tagged(
            "two_consoles",
            format!("{n} consoles (303a:1001) are on the bus"),
        ));
    }
    Ok(())
}

/// P3 and K5 for the `command` and `console` routes: `entry` (from a listing the job just made) passes K5 when
/// `expected_mac` is given, is the only console on a fresh listing at that path with that serial, and is opened
/// once. `Refused` for K5 (`console_other`) and two consoles; `Failed` with `port_busy` or `lost` for the open.
pub fn open_checked(
    world: &dyn PortWorld,
    entry: &PortEntry,
    expected_mac: Option<&str>,
) -> Result<Box<dyn ConsolePort>, Stop> {
    if !entry.is_console() {
        return Err(Stop::Failed(FlashError::Other(format!(
            "refused: {} is not a 303a:1001 console",
            entry.tag()
        ))));
    }
    if let Some(mac) = expected_mac {
        check_console_serial(entry, mac).map_err(|r| Stop::Refused(vec![r]))?;
    }
    let listing = world
        .list()
        .map_err(|e| FlashError::Lost(format!("cannot list the USB ports: {e}")))?;
    match consoles(&listing).as_slice() {
        [] => {
            return Err(Stop::Failed(FlashError::Lost(format!(
                "the console {} left the bus",
                entry.path
            ))))
        }
        [one] if one.path == entry.path && one.serial == entry.serial => {}
        [one] => {
            return Err(Stop::Failed(FlashError::Lost(format!(
                "the console on the bus is {} ({:?}), not {} ({:?})",
                one.path, one.serial, entry.path, entry.serial
            ))))
        }
        many => {
            return Err(Stop::Refused(vec![Refusal::new(
                "two_consoles",
                format!(
                    "consoles on the bus: {}",
                    many.iter()
                        .map(|e| e.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )]))
        }
    }
    world.open_console(entry).map_err(|e| {
        Stop::Failed(match open_error_kind(&e) {
            "port_busy" => FlashError::tagged("port_busy", e),
            _ => FlashError::Lost(e.to_string()),
        })
    })
}

/// [`open_checked`], then the connector's reset into the downloader and sync: the flasher (guarded by its
/// connector when the connector knows the world, as [`super::EspflashConnector`] always does) and when the reset
/// reached the port.
pub fn connect_console(
    world: &dyn PortWorld,
    conn: &dyn Connector,
    entry: &PortEntry,
    expected_mac: Option<&str>,
) -> Result<(Box<dyn Flasher>, Option<Instant>), Stop> {
    let port = open_checked(world, entry, expected_mac)?;
    conn.connect_at(port).map_err(Stop::Failed)
}

/// The port guard around a flasher: before every operation the bus is listed again and [`recheck`]ed (`strict`
/// for everything but the hard reset, which needs only its own console still there); a failed listing stops too
/// (as `tools/hw`'s `require_console` refuses when it cannot list). The connectors wrap their flashers in it.
pub fn guarded(
    inner: Box<dyn Flasher>,
    world: Arc<dyn PortWorld>,
    entry: PortEntry,
) -> Box<dyn Flasher> {
    Box::new(Guarded {
        inner,
        world,
        entry,
    })
}

#[derive(Debug)]
struct Guarded {
    inner: Box<dyn Flasher>,
    world: Arc<dyn PortWorld>,
    entry: PortEntry,
}

impl Guarded {
    fn check(&self, strict: bool) -> Result<(), FlashError> {
        let listing = self.world.list().map_err(|e| {
            FlashError::Lost(format!(
                "cannot list the USB ports to re-check the console: {e}"
            ))
        })?;
        recheck(&listing, &self.entry, strict).inspect_err(|e| {
            tracing::warn!(path = %self.entry.path, error = %e, "m80-flash: the port guard stopped the session");
        })
    }
}

impl Flasher for Guarded {
    fn watchdogs_off(&mut self) -> Result<(), FlashError> {
        self.check(true)?;
        self.inner.watchdogs_off()
    }
    fn chip(&mut self) -> Result<super::ChipInfo, FlashError> {
        self.check(true)?;
        self.inner.chip()
    }
    fn security(&mut self) -> Result<super::SecurityInfo, FlashError> {
        self.check(true)?;
        self.inner.security()
    }
    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError> {
        self.check(true)?;
        self.inner.read(addr, len, progress)
    }
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
        self.check(true)?;
        self.inner.md5(addr, len)
    }
    fn write_region(
        &mut self,
        addr: u32,
        data: &[u8],
        progress: Progress<'_>,
    ) -> Result<(), FlashError> {
        self.check(true)?;
        self.inner.write_region(addr, data, progress)
    }
    fn hard_reset(&mut self) -> Result<(), FlashError> {
        self.check(false)?;
        self.inner.hard_reset()
    }
}
