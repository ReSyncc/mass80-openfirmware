//! Plugin packages and the host-side plugin runtime seam.
//!
//! A plugin package is a directory with a `manifest.json`, an optional device half (`device.wasm`,
//! runs on the keyboard), assets, and an optional host half (`host.wasm`, runs inside `m80d`, never
//! uploaded to the device). See PROTOCOL.md "plugins (chan 3)".
//!
//! * [`manifest`] — `manifest.json` schema, parsing and validation.
//! * [`package`] — validating a package directory and listing the files to upload.
//! * [`host`] — the [`PluginHost`](host::PluginHost) trait the service drives, plus a
//!   [`NullPluginHost`](host::NullPluginHost) that tracks plugins without executing anything.
//! * `wasm` (feature `wasm`) — placeholder for the WebAssembly runtime (documented TODO).

pub mod host;
pub mod manifest;
pub mod package;
#[cfg(feature = "wasm")]
pub mod wasm;

pub use host::{NullPluginHost, PluginHost, PluginHostError};
pub use manifest::{Manifest, ManifestError, Permission};
pub use package::{Package, PackageError, PackageFile};
