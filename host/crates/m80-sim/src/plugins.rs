//! Simulated plugin registry over `<sd root>/plugins/<id>/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use m80_plugin::Manifest;
use m80_proto::chan::plugins::PluginInfo;
use m80_proto::msg::ErrorCode;

use crate::sd::DevErr;

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    ver: String,
    has_device: bool,
}

/// Installed plugins and their enabled flags. Enabled flags persist across simulated reboots (like
/// NVS on the device); the installed set is rebuilt from the SD card on boot and on RESCAN.
#[derive(Debug)]
pub struct Registry {
    dir: PathBuf,
    installed: BTreeMap<String, Entry>,
    enabled: BTreeSet<String>,
    /// Packages skipped on the last scan, with the reason (for diagnostics/tests).
    pub rejected: Vec<(String, String)>,
}

impl Registry {
    /// Registry for `<root>/plugins`.
    pub fn new(root: &Path) -> Registry {
        let mut r = Registry {
            dir: root.join("plugins"),
            installed: BTreeMap::new(),
            enabled: BTreeSet::new(),
            rejected: Vec::new(),
        };
        r.scan();
        r
    }

    /// Re-reads the plugins directory.
    pub fn scan(&mut self) {
        self.installed.clear();
        self.rejected.clear();
        let Ok(rd) = fs::read_dir(&self.dir) else {
            return;
        };
        for e in rd.flatten() {
            let Ok(dir_name) = e.file_name().into_string() else {
                continue;
            };
            if dir_name.starts_with('.') || !e.path().is_dir() {
                continue;
            }
            match load_entry(&e.path(), &dir_name) {
                Ok(entry) => {
                    self.installed.insert(dir_name, entry);
                }
                Err(why) => {
                    tracing::warn!(plugin = %dir_name, %why, "sim: skipping plugin");
                    self.rejected.push((dir_name, why));
                }
            }
        }
        let installed = &self.installed;
        self.enabled.retain(|id| installed.contains_key(id));
    }

    /// LIST payload.
    pub fn list(&self) -> Vec<PluginInfo> {
        self.installed
            .iter()
            .map(|(id, e)| {
                let enabled = self.enabled.contains(id);
                PluginInfo {
                    id: id.clone(),
                    name: e.name.clone(),
                    ver: e.ver.clone(),
                    enabled,
                    running: enabled && e.has_device,
                    has_device: e.has_device,
                }
            })
            .collect()
    }

    /// True if `id` is installed and enabled.
    pub fn is_enabled(&self, id: &str) -> bool {
        self.installed.contains_key(id) && self.enabled.contains(id)
    }

    fn require(&self, id: &str) -> Result<(), DevErr> {
        if self.installed.contains_key(id) {
            Ok(())
        } else {
            Err(DevErr::new(
                ErrorCode::NotFound,
                format!("no plugin {id:?}"),
            ))
        }
    }

    /// ENABLE / DISABLE.
    pub fn set_enabled(&mut self, id: &str, on: bool) -> Result<(), DevErr> {
        self.require(id)?;
        if on {
            self.enabled.insert(id.to_owned());
        } else {
            self.enabled.remove(id);
        }
        Ok(())
    }

    /// UNINSTALL: removes the package directory.
    pub fn uninstall(&mut self, id: &str) -> Result<(), DevErr> {
        self.require(id)?;
        fs::remove_dir_all(self.dir.join(id))
            .map_err(|e| DevErr::new(ErrorCode::Internal, e.to_string()))?;
        self.installed.remove(id);
        self.enabled.remove(id);
        Ok(())
    }
}

fn load_entry(dir: &Path, dir_name: &str) -> Result<Entry, String> {
    let json =
        fs::read_to_string(dir.join("manifest.json")).map_err(|e| format!("manifest.json: {e}"))?;
    let m = Manifest::parse(&json).map_err(|e| e.to_string())?;
    if m.id != dir_name {
        return Err(format!("manifest id {:?} does not match directory", m.id));
    }
    let has_device = m
        .device_wasm
        .as_ref()
        .is_some_and(|p| dir.join(p).is_file());
    Ok(Entry {
        name: m.name,
        ver: m.version,
        has_device,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(root: &Path, id: &str, manifest: &str, device: bool) {
        let d = root.join("plugins").join(id);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("manifest.json"), manifest).unwrap();
        if device {
            fs::write(d.join("device.wasm"), b"\0asm").unwrap();
        }
    }

    #[test]
    fn scan_enable_uninstall() {
        let t = tempfile::tempdir().unwrap();
        pkg(
            t.path(),
            "clock",
            r#"{"id":"clock","name":"Clock","version":"1.0.0","device_wasm":"device.wasm"}"#,
            true,
        );
        pkg(
            t.path(),
            "other",
            r#"{"id":"mismatch","name":"X","version":"1.0.0"}"#,
            false,
        );
        pkg(t.path(), "broken", "{", false);
        let mut r = Registry::new(t.path());
        assert_eq!(r.list().len(), 1);
        assert_eq!(r.rejected.len(), 2);
        assert!(!r.list()[0].enabled);
        r.set_enabled("clock", true).unwrap();
        let l = r.list();
        assert!(l[0].enabled && l[0].running && l[0].has_device);
        assert_eq!(
            r.set_enabled("nope", true).unwrap_err().0,
            ErrorCode::NotFound
        );
        r.scan();
        assert!(r.is_enabled("clock"), "enabled flag survives rescan");
        r.uninstall("clock").unwrap();
        assert!(r.list().is_empty());
        assert!(!t.path().join("plugins/clock").exists());
    }
}
