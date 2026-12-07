//! WebAssembly runtime for plugins' host halves — **TODO, not implemented**.
//!
//! This module exists so the feature flag and the type are in place; [`WasmPluginHost`] currently
//! reports [`PluginHostError::Unsupported`] for everything.
//!
//! Plan:
//!
//! 1. **Engine.** Prefer `wasmi` (pure-Rust interpreter, small binary and RSS, no JIT pages — fits
//!    the "few MB idle" budget of the service) over `wasmtime` (much faster, but ~10 MB+ of code
//!    and a JIT). Plugin host halves are expected to be light (format data, poll an API).
//! 2. **ABI.** Plugins export `m80_init()`, `m80_on_message(method: u32, ptr: u32, len: u32)` and
//!    `m80_tick()`; the host exports `m80_send(method, ptr, len)` plus permission-gated imports
//!    (`m80_stats`, `m80_time`, `m80_http_get` for `network`, ...). Only imports for permissions
//!    in the manifest *and granted by the user* are linked; anything else fails instantiation.
//! 3. **Isolation.** One store per plugin with fuel metering (bounded work per call) and a memory
//!    limit; a trapping plugin is unloaded and reported via the IPC `plugins.list` status.
//! 4. **Scheduling.** Calls run on a dedicated blocking thread so a slow plugin never stalls the
//!    link; messages are queued per plugin.
//! 5. **Channels.** `open_channel` is invoked when the device half sends `control.OPEN` for the
//!    plugin; frames on that dynamic channel are routed to `on_message`.

use crate::host::{OutgoingMessage, PluginHost, PluginHostError};
use crate::manifest::Manifest;

/// Placeholder WASM-backed plugin host. Every operation returns `Unsupported`.
#[derive(Debug, Default)]
pub struct WasmPluginHost;

const TODO: &str = "WASM plugin runtime is not implemented yet (see m80-plugin/src/wasm.rs)";

impl PluginHost for WasmPluginHost {
    fn load(
        &mut self,
        _manifest: &Manifest,
        _package_dir: &std::path::Path,
    ) -> Result<(), PluginHostError> {
        Err(PluginHostError::Unsupported(TODO.into()))
    }

    fn unload(&mut self, _id: &str) {}

    fn open_channel(&mut self, _id: &str, _chan: u8) -> Result<(), PluginHostError> {
        Err(PluginHostError::Unsupported(TODO.into()))
    }

    fn on_message(
        &mut self,
        _id: &str,
        _method: u16,
        _payload: &[u8],
    ) -> Result<Vec<OutgoingMessage>, PluginHostError> {
        Err(PluginHostError::Unsupported(TODO.into()))
    }

    fn loaded(&self) -> Vec<String> {
        Vec::new()
    }
}
