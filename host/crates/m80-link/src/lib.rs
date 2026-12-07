//! Async link layer for the M80 Link protocol.
//!
//! * [`transport`] — byte-stream transports (serial with VID/PID discovery, TCP) behind the
//!   [`Connector`] trait.
//! * [`session`] — one live connection: correlation of REQ/RSP by `(chan, seq)`, timeout + retry with
//!   the same `seq`, duplicate-request suppression, event fan-out, fault injection hooks. Symmetric:
//!   the device simulator uses it too.
//! * [`handshake`] — HELLO and frame-size negotiation.
//! * [`supervisor`] — reconnect loop with backoff, keepalive and device-restart detection by
//!   `boot_id`, observable through a `watch` channel.
//!
//! Channel 4 (keyboard) is reserved by the protocol; a future keyboard-management module only needs
//! [`LinkHandle::call`] / [`LinkHandle::request_raw`] on that channel — nothing here is specific to
//! channels 1–3.

pub mod handshake;
pub mod session;
pub mod supervisor;
pub mod transport;

use m80_proto::msg::{ErrorCode, PayloadError};
use m80_proto::FrameError;

pub use handshake::{HelloConfig, Negotiated};
pub use session::{
    FaultAction, FaultInjector, IncomingRequest, Session, SessionConfig, SessionHandle,
    SessionStats,
};
pub use supervisor::{BootIdTracker, Link, LinkConfig, LinkHandle, LinkInfo, LinkState};
pub use transport::{
    connector_for, pick_port, BoxFuture, BoxTransport, Connector, DeviceChoiceCell, Endpoint,
    FnConnector, PortInfo, TcpConnector, Transport, UsbFilter, UsbId,
};
#[cfg(feature = "serial")]
pub use transport::{list_ports, SerialConnector};

/// Errors surfaced by the link layer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// No device session is established.
    #[error("not linked to a device")]
    NotLinked,
    /// No RSP/ERR after all attempts.
    #[error("request timed out after {attempts} attempt(s)")]
    Timeout {
        /// Attempts made (1 + retries).
        attempts: u32,
    },
    /// The peer answered with ERR.
    #[error("device error {code}: {msg}")]
    Remote {
        /// Error code.
        code: ErrorCode,
        /// Message from the peer.
        msg: String,
    },
    /// The session closed (explicitly, or the transport ended).
    #[error("link closed")]
    Closed,
    /// Transport I/O failure.
    #[error("i/o error: {0}")]
    Io(String),
    /// The frame could not be encoded (too large for the negotiated limit).
    #[error("frame error: {0}")]
    Frame(#[from] FrameError),
    /// The peer's payload could not be decoded.
    #[error("bad payload from peer: {0}")]
    Payload(PayloadError),
    /// The device cannot be used by this host (protocol version, frame size).
    #[error("incompatible device: {0}")]
    Incompatible(String),
}
