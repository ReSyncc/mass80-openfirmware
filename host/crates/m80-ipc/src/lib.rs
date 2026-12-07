//! The local IPC API of the `m80d` service (documented in `host/docs/IPC.md`).
//!
//! * [`rpc`] — JSON-RPC 2.0 envelopes and error codes.
//! * [`api`] — typed parameters, results and notification payloads for every method. Both the
//!   server (in `m80d`) and clients use these types, so they cannot drift apart.
//! * [`paths`] — where the socket / named pipe lives.
//! * [`local`] — Unix domain socket / Windows named pipe streams and listener.
//! * [`client`] — an async client (used by `m80ctl` and tests; a Tauri backend can use it too).
//!
//! Framing: one JSON value per line (UTF-8, `\n`-terminated), in both directions.

pub mod api;
pub mod client;
pub mod local;
pub mod paths;
pub mod rpc;

pub use client::{Client, ClientError};

/// Maximum accepted line length (bytes) on the IPC stream.
pub const MAX_LINE: usize = 1024 * 1024;
