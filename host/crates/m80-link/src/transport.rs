//! Byte-stream transports and the connectors that open them.
//!
//! A [`Transport`] is anything that is `AsyncRead + AsyncWrite`. A [`Connector`] opens a fresh
//! transport each time the supervisor (re)connects. Implementations:
//!
//! * [`TcpConnector`] — `tcp://127.0.0.1:PORT`, used for the emulator's UART bridge and `m80-sim`.
//! * [`SerialConnector`] (feature `serial`) — a fixed port path, or auto-discovery of the USB port
//!   whose VID/PID **and** product string match ([`UsbFilter`]); with
//!   [`SerialConnector::auto_with_choice`] only the keyboard whose device id a shared cell names
//!   (`docs/contracts/gaps1/README.md` "Row 36").
//! * [`FnConnector`] — wraps a closure; used by tests and the in-process simulator harness.

use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

use tokio::io::{AsyncRead, AsyncWrite};

/// A bidirectional byte stream carrying M80 Link frames.
pub trait Transport: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Transport for T {}

/// Boxed transport.
pub type BoxTransport = Box<dyn Transport>;

/// Boxed, sendable future (object-safe async in traits without extra dependencies).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Opens transports. Called once per connection attempt.
pub trait Connector: Send + Sync + 'static {
    /// Opens a new transport.
    fn connect(&self) -> BoxFuture<'_, io::Result<BoxTransport>>;
    /// Human-readable endpoint description for status/logs (e.g. `tcp://127.0.0.1:7880`).
    fn describe(&self) -> String;
}

impl fmt::Debug for dyn Connector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Connector({})", self.describe())
    }
}

/// USB vendor/product id.
///
/// The default, `0x303A:0x4001`, is Espressif's TinyUSB *default* CDC VID/PID, which m80fw keeps: it is
/// shared with the stock vendor firmware and every other esp_tinyusb CDC device, so discovery also
/// requires m80fw's product string ([`UsbFilter`]). Both are configurable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbId {
    /// USB vendor id.
    pub vid: u16,
    /// USB product id.
    pub pid: u16,
}

impl Default for UsbId {
    fn default() -> Self {
        UsbId {
            vid: 0x303A,
            pid: 0x4001,
        }
    }
}

impl fmt::Display for UsbId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:04x}", self.vid, self.pid)
    }
}

/// The USB product string m80fw reports (`CONFIG_M80_LINK_USB_PRODUCT`).
pub const M80FW_USB_PRODUCT: &str = "MASS80 Screen (m80fw)";

/// Prefix of the USB serial number m80fw derives from the chip's factory MAC
/// (`CONFIG_M80_LINK_USB_SERIAL_PREFIX`): `M80-` + 12 hex digits.
pub const M80FW_USB_SERIAL_PREFIX: &str = "M80-";

/// The ESP32 family's built-in USB-Serial-JTAG (console and flashing): never the M80 Link, so never
/// picked, whatever the filter says.
pub const USB_SERIAL_JTAG: UsbId = UsbId {
    vid: 0x303A,
    pid: 0x1001,
};

/// What `auto` discovery looks for: VID/PID and, unless `product` is `None`, the exact USB product
/// string (VID/PID alone are shared with other firmwares on the same chip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbFilter {
    /// VID/PID.
    pub id: UsbId,
    /// Required USB product string; `None` matches on VID/PID alone.
    pub product: Option<String>,
}

impl Default for UsbFilter {
    fn default() -> Self {
        UsbFilter {
            id: UsbId::default(),
            product: Some(M80FW_USB_PRODUCT.into()),
        }
    }
}

impl fmt::Display for UsbFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.product {
            Some(p) => write!(f, "{} {p:?}", self.id),
            None => write!(f, "{}", self.id),
        }
    }
}

impl UsbFilter {
    /// Does a USB port with these descriptors carry the M80 Link?
    pub fn matches(&self, vid: u16, pid: u16, product: Option<&str>) -> bool {
        let id = UsbId { vid, pid };
        if id == USB_SERIAL_JTAG || id != self.id {
            return false;
        }
        match &self.product {
            None => true,
            Some(want) => product.is_some_and(|p| p.trim_end_matches(['\0', ' ']) == want),
        }
    }
}

/// The device id (as HELLO reports it: 12 lowercase hex digits) in an m80fw USB serial number
/// `M80-<12 hex digits>`, if it is one.
pub fn device_id_from_serial(serial: &str) -> Option<String> {
    let hex = serial.strip_prefix(M80FW_USB_SERIAL_PREFIX)?;
    (hex.len() == 12 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

/// Where to find the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// Discover a USB serial port by VID/PID.
    Auto,
    /// A specific serial port (`/dev/cu.usbmodem1101`, `COM3`, ...).
    Serial(String),
    /// TCP `host:port` (emulator / simulator).
    Tcp(String),
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Endpoint::Auto => f.write_str("auto"),
            Endpoint::Serial(p) => write!(f, "serial://{p}"),
            Endpoint::Tcp(a) => write!(f, "tcp://{a}"),
        }
    }
}

/// Error parsing an endpoint string.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid endpoint {0:?}: expected \"auto\", \"tcp://HOST:PORT\", \"serial://PATH\" or a port path")]
pub struct EndpointParseError(pub String);

impl FromStr for Endpoint {
    type Err = EndpointParseError;

    /// Accepts `auto`, `tcp://host:port`, `serial://path`, or a bare port path (`/dev/...`, `COMn`).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("auto") {
            return Ok(Endpoint::Auto);
        }
        if let Some(addr) = s.strip_prefix("tcp://") {
            let ok = addr
                .rsplit_once(':')
                .is_some_and(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok());
            return if ok {
                Ok(Endpoint::Tcp(addr.to_owned()))
            } else {
                Err(EndpointParseError(s.to_owned()))
            };
        }
        if let Some(path) = s.strip_prefix("serial://") {
            return if path.is_empty() {
                Err(EndpointParseError(s.to_owned()))
            } else {
                Ok(Endpoint::Serial(path.to_owned()))
            };
        }
        let upper = s.to_ascii_uppercase();
        if s.starts_with('/') || (upper.starts_with("COM") && upper[3..].parse::<u32>().is_ok()) {
            return Ok(Endpoint::Serial(s.to_owned()));
        }
        Err(EndpointParseError(s.to_owned()))
    }
}

/// Builds the connector for an endpoint. Serial endpoints need the `serial` feature.
pub fn connector_for(
    endpoint: &Endpoint,
    usb: &UsbFilter,
    baud: u32,
) -> io::Result<Arc<dyn Connector>> {
    match endpoint {
        Endpoint::Tcp(addr) => Ok(Arc::new(TcpConnector::new(addr.clone()))),
        #[cfg(feature = "serial")]
        Endpoint::Serial(path) => Ok(Arc::new(SerialConnector::path(path.clone(), baud))),
        #[cfg(feature = "serial")]
        Endpoint::Auto => Ok(Arc::new(SerialConnector::auto(usb.clone(), baud))),
        #[cfg(not(feature = "serial"))]
        _ => {
            let _ = (usb, baud);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "serial support not compiled in (enable the `serial` feature)",
            ))
        }
    }
}

/// Connects over TCP. Sets `TCP_NODELAY` (frames are small and latency matters more than
/// throughput).
#[derive(Debug, Clone)]
pub struct TcpConnector {
    addr: String,
}

impl TcpConnector {
    /// `addr` is `host:port`.
    pub fn new(addr: impl Into<String>) -> Self {
        TcpConnector { addr: addr.into() }
    }
}

impl Connector for TcpConnector {
    fn connect(&self) -> BoxFuture<'_, io::Result<BoxTransport>> {
        Box::pin(async move {
            let s = tokio::net::TcpStream::connect(&self.addr).await?;
            s.set_nodelay(true)?;
            Ok(Box::new(s) as BoxTransport)
        })
    }

    fn describe(&self) -> String {
        format!("tcp://{}", self.addr)
    }
}

/// Connector backed by a closure; each call must produce a fresh transport.
pub struct FnConnector {
    f: Box<dyn Fn() -> BoxFuture<'static, io::Result<BoxTransport>> + Send + Sync>,
    name: String,
}

impl fmt::Debug for FnConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FnConnector({})", self.name)
    }
}

impl FnConnector {
    /// Wraps `f`; `name` is what [`Connector::describe`] returns.
    pub fn new<F>(name: impl Into<String>, f: F) -> Self
    where
        F: Fn() -> BoxFuture<'static, io::Result<BoxTransport>> + Send + Sync + 'static,
    {
        FnConnector {
            f: Box::new(f),
            name: name.into(),
        }
    }
}

impl Connector for FnConnector {
    fn connect(&self) -> BoxFuture<'_, io::Result<BoxTransport>> {
        (self.f)()
    }

    fn describe(&self) -> String {
        self.name.clone()
    }
}

/// A serial port seen during enumeration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    /// OS path (`/dev/cu.usbmodem1101`, `COM3`).
    pub path: String,
    /// USB vendor id, if a USB port.
    pub vid: Option<u16>,
    /// USB product id, if a USB port.
    pub pid: Option<u16>,
    /// USB serial number string.
    pub serial_number: Option<String>,
    /// USB manufacturer string.
    pub manufacturer: Option<String>,
    /// USB product string.
    pub product: Option<String>,
    /// True if the port matches the configured [`UsbFilter`] (VID/PID and product string).
    pub matches: bool,
    /// For a matching port: the device id in its m80fw serial number (`M80-<mac>` → the 12 hex
    /// digits HELLO reports as `device_id`), which tells two keyboards apart before connecting.
    pub device_id: Option<String>,
}

impl PortInfo {
    /// A USB serial port from its descriptors, matched against `filter` (enumeration only).
    pub fn usb(
        path: String,
        vid: u16,
        pid: u16,
        serial_number: Option<String>,
        manufacturer: Option<String>,
        product: Option<String>,
        filter: &UsbFilter,
    ) -> PortInfo {
        let matches = filter.matches(vid, pid, product.as_deref());
        PortInfo {
            device_id: serial_number
                .as_deref()
                .filter(|_| matches)
                .and_then(device_id_from_serial),
            path,
            vid: Some(vid),
            pid: Some(pid),
            serial_number,
            manufacturer,
            product,
            matches,
        }
    }

    /// A port that is not USB (never matches).
    pub fn other(path: String) -> PortInfo {
        PortInfo {
            path,
            vid: None,
            pid: None,
            serial_number: None,
            manufacturer: None,
            product: None,
            matches: false,
            device_id: None,
        }
    }
}

/// The chosen keyboard's device id, shared between the service (which writes it) and the `auto`
/// connector (which reads it on every attempt); `None`: any matching keyboard.
pub type DeviceChoiceCell = Arc<RwLock<Option<String>>>;

/// Picks the best candidate among matching ports: with a `choice`, only the matching port whose
/// `device_id` equals it (none when that keyboard is not attached: never another one); without,
/// any matching port. On macOS every USB modem appears twice (`/dev/tty.*` and `/dev/cu.*`); the
/// callout device `cu.*` is the right one for an initiating client because opening `tty.*` blocks
/// until DCD is asserted.
pub fn pick_port<'a>(ports: &'a [PortInfo], choice: Option<&str>) -> Option<&'a PortInfo> {
    let mut candidates: Vec<&PortInfo> = ports
        .iter()
        .filter(|p| p.matches)
        .filter(|p| choice.is_none_or(|c| p.device_id.as_deref() == Some(c)))
        .collect();
    candidates.sort_by_key(|p| (!p.path.contains("/cu."), p.path.clone()));
    candidates.into_iter().next()
}

/// The `auto` connector's error when no port fits: `no USB serial device <filter>`, and `with id <id>`
/// when a keyboard is chosen (`ErrorKind::NotFound`, which the supervisor reads as "no device").
pub fn no_device_error(filter: &UsbFilter, choice: Option<&str>) -> io::Error {
    let msg = match choice {
        Some(id) => format!("no USB serial device {filter} with id {id}"),
        None => format!("no USB serial device {filter}"),
    };
    io::Error::new(io::ErrorKind::NotFound, msg)
}

#[cfg(feature = "serial")]
pub use serial::{list_ports, SerialConnector};

#[cfg(feature = "serial")]
mod serial {
    use super::*;
    use tokio_serial::{SerialPort, SerialPortBuilderExt, SerialPortType};

    /// Enumerates serial ports and marks the ones matching `filter`. Enumeration does not open
    /// any port.
    pub fn list_ports(filter: &UsbFilter) -> io::Result<Vec<PortInfo>> {
        let ports = tokio_serial::available_ports().map_err(io::Error::other)?;
        Ok(ports
            .into_iter()
            .map(|p| match p.port_type {
                SerialPortType::UsbPort(u) => PortInfo::usb(
                    p.port_name,
                    u.vid,
                    u.pid,
                    u.serial_number,
                    u.manufacturer,
                    u.product,
                    filter,
                ),
                _ => PortInfo::other(p.port_name),
            })
            .collect())
    }

    #[derive(Debug, Clone)]
    enum Target {
        Path(String),
        Auto(UsbFilter, Option<DeviceChoiceCell>),
    }

    /// Opens a USB CDC-ACM serial port. The baud rate is irrelevant for CDC-ACM but required by
    /// the OS APIs.
    #[derive(Debug, Clone)]
    pub struct SerialConnector {
        target: Target,
        baud: u32,
    }

    impl SerialConnector {
        /// A fixed port path.
        pub fn path(path: impl Into<String>, baud: u32) -> Self {
            SerialConnector {
                target: Target::Path(path.into()),
                baud,
            }
        }

        /// Discover the port ([`UsbFilter`]) on every connection attempt.
        pub fn auto(usb: UsbFilter, baud: u32) -> Self {
            SerialConnector {
                target: Target::Auto(usb, None),
                baud,
            }
        }

        /// [`auto`](Self::auto), reading `choice` on every connection attempt: while it names a
        /// device id, only the matching port with that id is opened, and the link waits while that
        /// keyboard is not attached (`no USB serial device <filter> with id <id>`).
        pub fn auto_with_choice(usb: UsbFilter, baud: u32, choice: DeviceChoiceCell) -> Self {
            SerialConnector {
                target: Target::Auto(usb, Some(choice)),
                baud,
            }
        }

        /// The port this connector opens among `ports` (enumeration-free: what an attempt does with
        /// the ports it listed). A fixed path is returned as it is.
        pub fn pick_path(&self, ports: &[PortInfo]) -> io::Result<String> {
            match &self.target {
                Target::Path(p) => Ok(p.clone()),
                Target::Auto(filter, choice) => {
                    let choice: Option<String> = choice
                        .as_ref()
                        .and_then(|c| c.read().unwrap_or_else(|e| e.into_inner()).clone());
                    pick_port(ports, choice.as_deref())
                        .map(|p| p.path.clone())
                        .ok_or_else(|| no_device_error(filter, choice.as_deref()))
                }
            }
        }

        fn resolve(&self) -> io::Result<String> {
            match &self.target {
                Target::Path(p) => Ok(p.clone()),
                Target::Auto(filter, _) => self.pick_path(&list_ports(filter)?),
            }
        }
    }

    impl Connector for SerialConnector {
        fn connect(&self) -> BoxFuture<'_, io::Result<BoxTransport>> {
            Box::pin(async move {
                let path = self.resolve()?;
                let mut port = tokio_serial::new(&path, self.baud)
                    .open_native_async()
                    .map_err(io::Error::other)?;
                // TinyUSB's CDC class only reports "connected" (and many firmwares only start
                // talking) once the host asserts DTR.
                let _ = port.write_data_terminal_ready(true);
                tracing::info!(%path, "serial port opened");
                Ok(Box::new(port) as BoxTransport)
            })
        }

        fn describe(&self) -> String {
            match &self.target {
                Target::Path(p) => format!("serial://{p}"),
                Target::Auto(filter, _) => format!("auto (usb {filter})"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_endpoints() {
        assert_eq!("auto".parse::<Endpoint>().unwrap(), Endpoint::Auto);
        assert_eq!(
            "tcp://127.0.0.1:7880".parse::<Endpoint>().unwrap(),
            Endpoint::Tcp("127.0.0.1:7880".into())
        );
        assert_eq!(
            "serial:///dev/cu.usbmodem1".parse::<Endpoint>().unwrap(),
            Endpoint::Serial("/dev/cu.usbmodem1".into())
        );
        assert_eq!(
            "/dev/ttyACM0".parse::<Endpoint>().unwrap(),
            Endpoint::Serial("/dev/ttyACM0".into())
        );
        assert_eq!(
            "COM7".parse::<Endpoint>().unwrap(),
            Endpoint::Serial("COM7".into())
        );
        for bad in [
            "tcp://nohost",
            "tcp://:1",
            "tcp://h:99999",
            "serial://",
            "bogus",
            "COMX",
        ] {
            assert!(bad.parse::<Endpoint>().is_err(), "{bad}");
        }
        assert_eq!(Endpoint::Tcp("h:1".into()).to_string(), "tcp://h:1");
    }

    #[test]
    fn default_usb_id_is_tinyusb_placeholder() {
        assert_eq!(UsbId::default().to_string(), "303a:4001");
    }

    fn port(path: &str, matches: bool) -> PortInfo {
        PortInfo {
            path: path.into(),
            vid: Some(0x303A),
            pid: Some(0x4001),
            serial_number: None,
            manufacturer: None,
            product: None,
            matches,
            device_id: None,
        }
    }

    /// A fake USB port descriptor, as enumeration reports it.
    fn usb(
        path: &str,
        vid: u16,
        pid: u16,
        product: Option<&str>,
        serial: Option<&str>,
    ) -> PortInfo {
        PortInfo::usb(
            path.into(),
            vid,
            pid,
            serial.map(Into::into),
            Some("m80 open firmware".into()),
            product.map(Into::into),
            &UsbFilter::default(),
        )
    }

    #[test]
    fn discovery_needs_vid_pid_and_the_product_string() {
        let f = UsbFilter::default();
        assert_eq!(f.to_string(), "303a:4001 \"MASS80 Screen (m80fw)\"");
        let ours = usb(
            "/dev/cu.usbmodem1",
            0x303A,
            0x4001,
            Some(M80FW_USB_PRODUCT),
            Some("M80-A1B2C3D4E5F6"),
        );
        assert!(ours.matches);
        assert_eq!(ours.device_id.as_deref(), Some("a1b2c3d4e5f6"));
        // the same generic VID/PID: the stock vendor firmware, any other esp_tinyusb CDC device
        for other in [
            usb(
                "/dev/cu.usbmodem2",
                0x303A,
                0x4001,
                Some("TinyUSB CDC"),
                Some("123456"),
            ),
            usb(
                "/dev/cu.usbmodem3",
                0x303A,
                0x4001,
                Some("Espressif Device"),
                None,
            ),
            usb(
                "/dev/cu.usbmodem4",
                0x303A,
                0x4001,
                None,
                Some("M80-A1B2C3D4E5F6"),
            ),
            usb(
                "/dev/cu.usbmodem5",
                0x303A,
                0x4001,
                Some("MASS80 Screen"),
                None,
            ),
        ] {
            assert!(!other.matches && other.device_id.is_none(), "{other:?}");
        }
        // the chip's USB-Serial-JTAG console never, even if configured
        let jtag = usb(
            "/dev/cu.usbmodem6",
            0x303A,
            0x1001,
            Some(M80FW_USB_PRODUCT),
            None,
        );
        assert!(!jtag.matches);
        let any_product = UsbFilter {
            id: USB_SERIAL_JTAG,
            product: None,
        };
        assert!(!any_product.matches(0x303A, 0x1001, Some("USB JTAG/serial debug unit")));
        // other VID/PID
        assert!(!usb("/dev/cu.x", 0x2341, 0x0043, Some(M80FW_USB_PRODUCT), None).matches);
        assert!(!PortInfo::other("/dev/cu.Bluetooth-Incoming-Port".into()).matches);
        // configurable: another product string, or VID/PID only
        let custom = UsbFilter {
            id: UsbId {
                vid: 0x1234,
                pid: 0x5678,
            },
            product: Some("My Screen".into()),
        };
        assert!(custom.matches(0x1234, 0x5678, Some("My Screen")));
        assert!(!custom.matches(0x1234, 0x5678, Some(M80FW_USB_PRODUCT)));
        let loose = UsbFilter {
            product: None,
            ..UsbFilter::default()
        };
        assert!(loose.matches(0x303A, 0x4001, None) && loose.matches(0x303A, 0x4001, Some("x")));
        assert_eq!(loose.to_string(), "303a:4001");
        // descriptor strings padded by the OS still match
        assert!(f.matches(0x303A, 0x4001, Some("MASS80 Screen (m80fw)\0")));
        // auto picks ours among look-alikes (callout device preferred)
        let ports = vec![
            usb(
                "/dev/cu.usbmodem2",
                0x303A,
                0x4001,
                Some("TinyUSB CDC"),
                None,
            ),
            usb(
                "/dev/tty.usbmodem1",
                0x303A,
                0x4001,
                Some(M80FW_USB_PRODUCT),
                Some("M80-00000000000A"),
            ),
            usb(
                "/dev/cu.usbmodem1",
                0x303A,
                0x4001,
                Some(M80FW_USB_PRODUCT),
                Some("M80-00000000000A"),
            ),
            jtag,
        ];
        assert_eq!(pick_port(&ports, None).unwrap().path, "/dev/cu.usbmodem1");
    }

    #[test]
    fn device_id_comes_from_an_m80fw_serial_number() {
        assert_eq!(
            device_id_from_serial("M80-0123456789AB").as_deref(),
            Some("0123456789ab")
        );
        for bad in [
            "0123456789AB",
            "M80-0123",
            "M80-0123456789ABCD",
            "M80-0123456789AG",
            "m80-0123456789AB",
            "",
        ] {
            assert_eq!(device_id_from_serial(bad), None, "{bad}");
        }
    }

    #[test]
    fn prefers_callout_device() {
        let ports = vec![
            port("/dev/tty.usbmodem1", true),
            port("/dev/cu.usbmodem1", true),
            port("/dev/cu.other", false),
        ];
        assert_eq!(pick_port(&ports, None).unwrap().path, "/dev/cu.usbmodem1");
        assert!(pick_port(&[port("/dev/cu.x", false)], None).is_none());
    }

    /// Two keyboards and the chip's port: the choice picks its keyboard, never the other one.
    fn two_keyboards() -> Vec<PortInfo> {
        vec![
            usb(
                "/dev/tty.usbmodem1101",
                0x303A,
                0x4001,
                Some(M80FW_USB_PRODUCT),
                Some("M80-A1B2C3D4E5F6"),
            ),
            usb(
                "/dev/cu.usbmodem1101",
                0x303A,
                0x4001,
                Some(M80FW_USB_PRODUCT),
                Some("M80-A1B2C3D4E5F6"),
            ),
            usb(
                "/dev/cu.usbmodem2101",
                0x303A,
                0x4001,
                Some(M80FW_USB_PRODUCT),
                Some("M80-0A0B0C0D0E0F"),
            ),
            usb("/dev/cu.usbmodem3101", 0x303A, 0x1001, None, None),
        ]
    }

    #[test]
    fn pick_port_honours_the_choice() {
        let ports = two_keyboards();
        // choice present: that keyboard's callout device
        assert_eq!(
            pick_port(&ports, Some("0a0b0c0d0e0f")).unwrap().path,
            "/dev/cu.usbmodem2101"
        );
        assert_eq!(
            pick_port(&ports, Some("a1b2c3d4e5f6")).unwrap().path,
            "/dev/cu.usbmodem1101"
        );
        // choice absent from the bus: none, never the other keyboard
        assert!(pick_port(&ports, Some("ffffffffffff")).is_none());
        // no choice (null): any matching keyboard, as before
        assert_eq!(
            pick_port(&ports, None).unwrap().path,
            "/dev/cu.usbmodem1101"
        );
        // a port that does not match never counts, even with the chosen id in its serial number
        let lookalike = vec![usb(
            "/dev/cu.usbmodem9",
            0x303A,
            0x4001,
            Some("TinyUSB CDC"),
            Some("M80-0A0B0C0D0E0F"),
        )];
        assert!(pick_port(&lookalike, Some("0a0b0c0d0e0f")).is_none());
    }

    #[test]
    fn the_no_device_error_names_the_choice() {
        let f = UsbFilter::default();
        let e = no_device_error(&f, Some("0a0b0c0d0e0f"));
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        assert_eq!(
            e.to_string(),
            "no USB serial device 303a:4001 \"MASS80 Screen (m80fw)\" with id 0a0b0c0d0e0f"
        );
        assert_eq!(
            no_device_error(&f, None).to_string(),
            "no USB serial device 303a:4001 \"MASS80 Screen (m80fw)\""
        );
    }

    /// The auto connector reads the cell on every attempt (enumeration-free: `pick_path` is what an
    /// attempt does with the ports it listed; no port is listed or opened here).
    #[cfg(feature = "serial")]
    #[test]
    fn the_auto_connector_reads_the_choice_on_every_attempt() {
        let cell: DeviceChoiceCell = Arc::new(RwLock::new(None));
        let c = SerialConnector::auto_with_choice(UsbFilter::default(), 115_200, cell.clone());
        assert_eq!(
            c.describe(),
            "auto (usb 303a:4001 \"MASS80 Screen (m80fw)\")"
        );
        let ports = two_keyboards();
        assert_eq!(c.pick_path(&ports).unwrap(), "/dev/cu.usbmodem1101");
        *cell.write().unwrap() = Some("0a0b0c0d0e0f".into());
        assert_eq!(c.pick_path(&ports).unwrap(), "/dev/cu.usbmodem2101");
        *cell.write().unwrap() = Some("ffffffffffff".into());
        let e = c.pick_path(&ports).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        assert!(e.to_string().ends_with("with id ffffffffffff"), "{e}");
        // the plain auto connector and a fixed path ignore choices
        let plain = SerialConnector::auto(UsbFilter::default(), 115_200);
        assert_eq!(plain.pick_path(&ports).unwrap(), "/dev/cu.usbmodem1101");
        let fixed = SerialConnector::path("/dev/cu.fixed", 115_200);
        assert_eq!(fixed.pick_path(&[]).unwrap(), "/dev/cu.fixed");
    }
}
