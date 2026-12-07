//! Plugin management: install (upload via the files channel, RESCAN, ENABLE), enable, disable,
//! uninstall, list — plus the local plugin store and the [`PluginHost`] for host halves.
//!
//! The local store (`<data dir>/plugins/<id>/`) keeps a copy of every installed package so the
//! host half (`host_wasm`, never uploaded) is available to the plugin host when the plugin is
//! enabled, also after a service restart. `plugins.list` takes each plugin's `description` from
//! that copy's manifest ([`description_of`]); the device is not read for it.

use std::path::{Path, PathBuf};

use m80_ipc::api;
use m80_link::SessionHandle;
use m80_plugin::{Manifest, Package, PluginHost};
use m80_proto::chan::plugins::{Disable, Enable, ListReq, Rescan, Uninstall, PLUGINS_DIR};

use crate::error::ServiceError;
use crate::features::files::transfer as files;

/// Plugin manager state.
#[derive(Debug)]
pub struct PluginManager {
    store: PathBuf,
    host: Box<dyn PluginHost>,
}

fn require_caps(session_caps: &[String], caps: &[&str]) -> Result<(), ServiceError> {
    for c in caps {
        if !session_caps.iter().any(|x| x == c) {
            return Err(ServiceError::Unsupported(format!("the \"{c}\" capability")));
        }
    }
    Ok(())
}

/// The longest `PluginEntry.description`, bytes.
pub const DESCRIPTION_MAX: usize = 1024;

/// A manifest's description as `plugins.list` reports it: trimmed, cut to [`DESCRIPTION_MAX`] bytes at a
/// character boundary; None when it has none or it is blank (`docs/contracts/gaps1/README.md` "Row 18").
pub fn description_of(m: &Manifest) -> Option<String> {
    let d = m.description.as_deref()?.trim();
    if d.is_empty() {
        return None;
    }
    let mut end = d.len().min(DESCRIPTION_MAX);
    while !d.is_char_boundary(end) {
        end -= 1;
    }
    Some(d[..end].trim_end().to_owned())
}

fn io(e: std::io::Error, p: &Path) -> ServiceError {
    ServiceError::Io(format!("{}: {e}", p.display()))
}

/// Copies a package into the store atomically (copy to a temp dir, then rename over).
fn store_package(pkg: &Package, store: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(store)?;
    let tmp = store.join(format!(".{}.tmp", pkg.manifest.id));
    let _ = std::fs::remove_dir_all(&tmp);
    for f in &pkg.files {
        let dst = tmp.join(&f.rel_path);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&f.local, &dst)?;
    }
    if pkg.files.is_empty() {
        std::fs::create_dir_all(&tmp)?;
    }
    let dst = store.join(&pkg.manifest.id);
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::rename(&tmp, &dst)
}

impl PluginManager {
    /// Manager with the given store directory and runtime.
    pub fn new(store: PathBuf, host: Box<dyn PluginHost>) -> Self {
        PluginManager { store, host }
    }

    /// Store directory.
    pub fn store(&self) -> &Path {
        &self.store
    }

    fn stored_manifest(&self, id: &str) -> Option<Manifest> {
        if !m80_plugin::manifest::valid_id(id) {
            return None;
        }
        let text = std::fs::read_to_string(self.store.join(id).join("manifest.json")).ok()?;
        Manifest::parse(&text).ok()
    }

    fn load_host_half(&mut self, id: &str) {
        if let Some(m) = self.stored_manifest(id).filter(Manifest::has_host) {
            let dir = self.store.join(id);
            if let Err(e) = self.host.load(&m, &dir) {
                tracing::warn!(plugin = id, error = %e, "host half not loaded");
            }
        }
    }

    /// Installs the package directory at `path`.
    pub async fn install(
        &mut self,
        session: &SessionHandle,
        caps: &[String],
        path: &Path,
        enable: bool,
        mut on_file: impl FnMut(&str),
    ) -> Result<api::PluginsInstallResult, ServiceError> {
        let p = path.to_path_buf();
        let pkg = tokio::task::spawn_blocking(move || Package::load(&p))
            .await
            .map_err(|e| ServiceError::Internal(e.to_string()))?
            .map_err(|e| ServiceError::InvalidPackage(e.to_string()))?;
        require_caps(caps, &["files", "plugins"])?;
        let dev_dir = pkg.device_dir();
        files::mkdir_p(session, &dev_dir).await?;
        for d in pkg.device_subdirs() {
            files::mkdir_p(session, &d).await?;
        }
        let (mut count, mut bytes) = (0u32, 0u64);
        for f in pkg.device_files() {
            let remote = format!("{dev_dir}/{}", f.rel_path);
            on_file(&remote);
            let out = files::push(session, &f.local, &remote, |_, _| {}).await?;
            count += 1;
            bytes += out.size;
        }
        {
            let pkg = pkg.clone();
            let store = self.store.clone();
            tokio::task::spawn_blocking(move || store_package(&pkg, &store))
                .await
                .map_err(|e| ServiceError::Internal(e.to_string()))?
                .map_err(|e| io(e, &self.store))?;
        }
        session.call(&Rescan).await?;
        let id = pkg.manifest.id.clone();
        if enable {
            session.call(&Enable { id: id.clone() }).await?;
            self.load_host_half(&id);
        }
        tracing::info!(plugin = %id, files = count, bytes, "plugin installed");
        Ok(api::PluginsInstallResult {
            id,
            name: pkg.manifest.name.clone(),
            version: pkg.manifest.version.clone(),
            files: count,
            bytes,
            enabled: enable,
        })
    }

    /// Lists device plugins merged with local host-half info.
    pub async fn list(
        &self,
        session: &SessionHandle,
        caps: &[String],
    ) -> Result<api::PluginsList, ServiceError> {
        require_caps(caps, &["plugins"])?;
        let rsp = session.call(&ListReq).await?;
        let loaded = self.host.loaded();
        Ok(api::PluginsList {
            plugins: rsp
                .plugins
                .into_iter()
                .map(|p| {
                    let stored = self.stored_manifest(&p.id);
                    api::PluginEntry {
                        has_host: stored.as_ref().is_some_and(Manifest::has_host),
                        description: stored.as_ref().and_then(description_of),
                        host_loaded: loaded.contains(&p.id),
                        id: p.id,
                        name: p.name,
                        version: p.ver,
                        enabled: p.enabled,
                        running: p.running,
                        has_device: p.has_device,
                    }
                })
                .collect(),
        })
    }

    /// ENABLE + load the host half.
    pub async fn enable(
        &mut self,
        session: &SessionHandle,
        caps: &[String],
        id: &str,
    ) -> Result<(), ServiceError> {
        require_caps(caps, &["plugins"])?;
        session.call(&Enable { id: id.into() }).await?;
        self.load_host_half(id);
        Ok(())
    }

    /// DISABLE + unload the host half.
    pub async fn disable(
        &mut self,
        session: &SessionHandle,
        caps: &[String],
        id: &str,
    ) -> Result<(), ServiceError> {
        require_caps(caps, &["plugins"])?;
        session.call(&Disable { id: id.into() }).await?;
        self.host.unload(id);
        Ok(())
    }

    /// UNINSTALL on the device, unload, and remove the local copy.
    pub async fn uninstall(
        &mut self,
        session: &SessionHandle,
        caps: &[String],
        id: &str,
    ) -> Result<(), ServiceError> {
        require_caps(caps, &["plugins"])?;
        session.call(&Uninstall { id: id.into() }).await?;
        self.host.unload(id);
        if m80_plugin::manifest::valid_id(id) {
            let dir = self.store.join(id);
            if dir.exists() {
                std::fs::remove_dir_all(&dir).map_err(|e| io(e, &dir))?;
            }
        }
        Ok(())
    }

    /// After (re)linking: load host halves of plugins the device reports as enabled.
    pub async fn sync_after_link(&mut self, session: &SessionHandle, caps: &[String]) {
        if require_caps(caps, &["plugins"]).is_err() {
            return;
        }
        match session.call(&ListReq).await {
            Ok(rsp) => {
                for p in rsp.plugins {
                    if p.enabled {
                        self.load_host_half(&p.id);
                    } else {
                        self.host.unload(&p.id);
                    }
                }
            }
            Err(e) => tracing::debug!(error = %e, "plugin sync skipped"),
        }
    }

    /// The plugin host (for routing dynamic-channel traffic).
    pub fn host_mut(&mut self) -> &mut dyn PluginHost {
        self.host.as_mut()
    }
}

/// `/plugins` on the device (re-exported for docs/tests).
pub const DEVICE_PLUGINS_DIR: &str = PLUGINS_DIR;

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(description: Option<&str>) -> Manifest {
        let mut v = serde_json::json!({"id": "dev.example.x", "name": "X", "version": "1.0.0",
            "device_wasm": "device.wasm", "permissions": []});
        if let Some(d) = description {
            v["description"] = serde_json::json!(d);
        }
        Manifest::parse(&v.to_string()).unwrap()
    }

    #[test]
    fn descriptions_are_trimmed_and_cut() {
        assert_eq!(
            description_of(&manifest(Some("  A large clock.\n"))).as_deref(),
            Some("A large clock.")
        );
        assert_eq!(description_of(&manifest(None)), None);
        assert_eq!(description_of(&manifest(Some(" \t "))), None, "blank");
        // 1023 ASCII bytes and a 2-byte character: cut before the character
        let long = format!("{}é and more", "d".repeat(1023));
        assert_eq!(description_of(&manifest(Some(&long))).unwrap(), "d".repeat(1023));
        let exact = "e".repeat(1100);
        assert_eq!(description_of(&manifest(Some(&exact))).unwrap().len(), DESCRIPTION_MAX);
    }
}
