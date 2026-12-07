//! The seam between the service and whatever executes plugins' host halves.
//!
//! The service (`m80d`) owns plugin *management* (install via the files channel, enable/disable on
//! the device, keeping a local copy of each package). It calls a [`PluginHost`] to start and stop
//! the host half of enabled plugins and to deliver messages arriving on a plugin's dynamic channel.
//!
//! Message flow once a runtime exists:
//!
//! ```text
//! device half ──control.OPEN{plugin}──▶ m80d ──PluginHost::open_channel──▶ host half
//! device half ◀──── chan N frames ────▶ m80d ◀──PluginHost::on_message────▶ host half
//! ```
//!
//! Only [`NullPluginHost`] exists today: it records which plugins would be loaded and rejects
//! channel traffic with "unsupported". See the `wasm` module (feature `wasm`) for the runtime plan.

use std::collections::BTreeMap;

use crate::manifest::Manifest;

/// Errors from a plugin host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PluginHostError {
    /// The plugin is not loaded.
    #[error("plugin {0:?} is not loaded")]
    NotLoaded(String),
    /// The runtime cannot do this (yet).
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// The plugin's code failed.
    #[error("plugin {id:?} failed: {msg}")]
    Failed {
        /// Plugin id.
        id: String,
        /// Failure description.
        msg: String,
    },
}

/// A frame a plugin's host half wants to send to its device half.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMessage {
    /// Plugin-defined method id.
    pub method: u16,
    /// Opaque CBOR payload.
    pub payload: Vec<u8>,
}

/// Runtime for plugins' host halves.
pub trait PluginHost: Send + Sync + std::fmt::Debug {
    /// Starts the host half of an installed, enabled plugin. `package_dir` is the service's local
    /// copy of the package (containing `host_wasm`).
    fn load(
        &mut self,
        manifest: &Manifest,
        package_dir: &std::path::Path,
    ) -> Result<(), PluginHostError>;

    /// Stops the host half (plugin disabled or uninstalled). Unknown ids are ignored.
    fn unload(&mut self, id: &str);

    /// The device opened (or the host opened) dynamic channel `chan` for plugin `id`.
    fn open_channel(&mut self, id: &str, chan: u8) -> Result<(), PluginHostError>;

    /// A frame arrived on the plugin's dynamic channel. Returns frames to send back.
    fn on_message(
        &mut self,
        id: &str,
        method: u16,
        payload: &[u8],
    ) -> Result<Vec<OutgoingMessage>, PluginHostError>;

    /// Ids of loaded plugins.
    fn loaded(&self) -> Vec<String>;
}

/// Tracks plugins without executing anything.
#[derive(Debug, Default)]
pub struct NullPluginHost {
    loaded: BTreeMap<String, Manifest>,
}

impl PluginHost for NullPluginHost {
    fn load(
        &mut self,
        manifest: &Manifest,
        _package_dir: &std::path::Path,
    ) -> Result<(), PluginHostError> {
        self.loaded.insert(manifest.id.clone(), manifest.clone());
        Ok(())
    }

    fn unload(&mut self, id: &str) {
        self.loaded.remove(id);
    }

    fn open_channel(&mut self, id: &str, _chan: u8) -> Result<(), PluginHostError> {
        if !self.loaded.contains_key(id) {
            return Err(PluginHostError::NotLoaded(id.into()));
        }
        Err(PluginHostError::Unsupported(
            "host halves are not executed (no WASM runtime in this build)".into(),
        ))
    }

    fn on_message(
        &mut self,
        id: &str,
        _method: u16,
        _payload: &[u8],
    ) -> Result<Vec<OutgoingMessage>, PluginHostError> {
        if !self.loaded.contains_key(id) {
            return Err(PluginHostError::NotLoaded(id.into()));
        }
        Err(PluginHostError::Unsupported(
            "host halves are not executed (no WASM runtime in this build)".into(),
        ))
    }

    fn loaded(&self) -> Vec<String> {
        self.loaded.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_host_tracks_but_does_not_run() {
        let m = Manifest::parse(r#"{"id":"p","name":"P","version":"1.0.0","host_wasm":"h.wasm"}"#)
            .unwrap();
        let mut h = NullPluginHost::default();
        assert!(matches!(
            h.open_channel("p", 16),
            Err(PluginHostError::NotLoaded(_))
        ));
        h.load(&m, std::path::Path::new("/tmp")).unwrap();
        assert_eq!(h.loaded(), vec!["p".to_string()]);
        assert!(matches!(
            h.on_message("p", 1, &[]),
            Err(PluginHostError::Unsupported(_))
        ));
        h.unload("p");
        h.unload("unknown");
        assert!(h.loaded().is_empty());
    }
}
