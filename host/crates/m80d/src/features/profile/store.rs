//! What the profile feature keeps on disk.
//!
//! * **`[profile]` in config.toml**: `name`, set by `profile.rename` ([`write_name`] rewrites only
//!   that table, keeps everything else, and refuses unless the result parses back to the same
//!   configuration with the new name).
//!
//!   ```toml
//!   [profile]
//!   name = "Work Mac"   # this computer's profile name; absent: the HELLO host name
//!   ```
//!
//! * **The sync state** ([`StateStore`]), in `<config dir>/profile/<host_id hex>/`: `state.json`
//!   (the rev the device last confirmed, `last_sync_ms`, and per section the hash and assets of
//!   its last good content) and `sections/<name>.cbor` (that content). It lives next to the
//!   config file so that services with different config directories never share it, and it is
//!   kept only when the config file's directory exists (a service with no config directory, as
//!   in the in-process test harness, keeps it in memory).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use m80_proto::chan::profile::{HostId, Rev};
use serde::{Deserialize, Serialize};

use super::section::{SectionAsset, SectionContent};
use super::snapshot::{check_name, sha256};

/// `[profile]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileSection {
    /// This computer's profile name (`profile.rename`); absent: the HELLO host name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Validator for [`crate::feature::ConfigSection`].
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: ProfileSection = v.clone().try_into().map_err(|e| e.to_string())?;
    if let Some(n) = &s.name {
        check_name(n).map_err(|e| format!("name: {e}"))?;
    }
    Ok(())
}

/// Sets `[profile] name` in the config file at `path` (created, with its directory, if missing),
/// keeping the rest, through the service's one config writer ([`crate::config::edit_section`]:
/// read-modify-write of `[profile]` under its lock, so a concurrent write of another feature's
/// section is kept). Refuses, leaving the file unchanged, unless the result parses back to the
/// old configuration with the new name.
pub fn write_name(path: &Path, name: &str) -> Result<(), String> {
    crate::config::edit_section(path, "profile", |current| {
        let mut section: ProfileSection = match current {
            Some(v) => v.clone().try_into().map_err(|e: toml::de::Error| e.to_string())?,
            None => ProfileSection::default(),
        };
        section.name = Some(name.to_string());
        Ok(Some(section))
    })
    .map(drop)
}

/// Writes `data` to `path` through a temporary file next to it (`<path>.<ext>`) renamed into
/// place; the temporary file is removed on failure.
pub fn replace_file(path: &Path, data: &[u8], ext: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(ext);
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

// ------------------------------------------------------------------------------------------
// sync state

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PersistedAsset {
    remote: String,
    sha256: String,
    size: u64,
    local: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
struct PersistedSection {
    /// SHA-256 of `sections/<name>.cbor`; null: the last good content was "no file".
    sha256: Option<String>,
    #[serde(default)]
    assets: Vec<PersistedAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
struct Persisted {
    v: u32,
    host_id: String,
    confirmed_rev: Option<String>,
    last_sync_ms: Option<u64>,
    #[serde(default)]
    sections: BTreeMap<String, PersistedSection>,
}

/// The persisted sync state of this computer's profile (module docs).
#[derive(Debug)]
pub struct StateStore {
    dir: Option<PathBuf>,
    data: Persisted,
}

impl StateStore {
    /// A store that keeps everything in memory.
    pub fn memory(host: Option<&HostId>) -> StateStore {
        StateStore {
            dir: None,
            data: Persisted {
                v: 1,
                host_id: host.map(HostId::hex).unwrap_or_default(),
                ..Persisted::default()
            },
        }
    }

    /// The store of `host` next to the config file at `config_path` (in memory when the config
    /// file's directory does not exist), loaded.
    pub fn open(config_path: &Path, host: &HostId) -> StateStore {
        let base = match config_path.parent() {
            Some(p) if p.as_os_str().is_empty() => PathBuf::from("."),
            Some(p) => p.to_path_buf(),
            None => return StateStore::memory(Some(host)),
        };
        if !base.is_dir() {
            tracing::info!(dir = %base.display(), "profile: no config directory; sync state kept in memory");
            return StateStore::memory(Some(host));
        }
        let dir = base.join("profile").join(host.hex());
        let mut store = StateStore {
            dir: Some(dir.clone()),
            data: Persisted {
                v: 1,
                host_id: host.hex(),
                ..Persisted::default()
            },
        };
        match std::fs::read(dir.join("state.json")) {
            Ok(b) => match serde_json::from_slice::<Persisted>(&b) {
                Ok(p) if p.v == 1 && p.host_id == host.hex() => store.data = p,
                Ok(_) => tracing::warn!(dir = %dir.display(), "profile: ignoring a state file of another format or host"),
                Err(e) => tracing::warn!(dir = %dir.display(), error = %e, "profile: unreadable state file ignored"),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!(dir = %dir.display(), error = %e, "profile: cannot read the state file"),
        }
        store
    }

    /// Where the state is kept (None: in memory).
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// The rev the device last confirmed, and the time of the last confirmation that made the
    /// profile synced.
    pub fn confirmed(&self) -> (Option<Rev>, Option<u64>) {
        (
            self.data.confirmed_rev.as_deref().and_then(Rev::from_hex),
            self.data.last_sync_ms,
        )
    }

    /// The last good content of every persisted section: `Some(None)` = "no file". Entries whose
    /// stored bytes are missing or do not match their hash are left out.
    pub fn sections(&self) -> BTreeMap<String, Option<SectionContent>> {
        let mut out = BTreeMap::new();
        for (name, s) in &self.data.sections {
            let Some(sha) = &s.sha256 else {
                out.insert(name.clone(), None);
                continue;
            };
            let Some(dir) = &self.dir else { continue };
            let Ok(bytes) = std::fs::read(dir.join("sections").join(format!("{name}.cbor"))) else {
                continue;
            };
            if m80_proto::to_hex(&sha256(&bytes)) != *sha {
                tracing::warn!(section = %name, "profile: stored section does not match its hash; ignored");
                continue;
            }
            let assets = s
                .assets
                .iter()
                .filter_map(|a| {
                    Some(SectionAsset {
                        remote: a.remote.clone(),
                        sha256: m80_proto::from_hex(&a.sha256)?.try_into().ok()?,
                        size: a.size,
                        local: a.local.clone(),
                    })
                })
                .collect();
            out.insert(name.clone(), Some(SectionContent { bytes, assets }));
        }
        out
    }

    /// Records a confirmation by the device.
    pub fn set_confirmed(&mut self, rev: Option<Rev>, last_sync_ms: Option<u64>) {
        let rev = rev.map(|r| r.hex());
        if self.data.confirmed_rev == rev && self.data.last_sync_ms == last_sync_ms {
            return;
        }
        self.data.confirmed_rev = rev;
        self.data.last_sync_ms = last_sync_ms;
        self.save();
    }

    /// Records a section's last good content (`None`: no file).
    pub fn set_section(&mut self, name: &str, content: Option<&SectionContent>) {
        let entry = PersistedSection {
            sha256: content.map(|c| m80_proto::to_hex(&sha256(&c.bytes))),
            assets: content
                .map(|c| {
                    c.assets
                        .iter()
                        .map(|a| PersistedAsset {
                            remote: a.remote.clone(),
                            sha256: m80_proto::to_hex(&a.sha256),
                            size: a.size,
                            local: a.local.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        };
        if self.data.sections.get(name) == Some(&entry) {
            return;
        }
        if let Some(dir) = &self.dir {
            let sections = dir.join("sections");
            let file = sections.join(format!("{name}.cbor"));
            match content {
                Some(c) => {
                    let r = std::fs::create_dir_all(&sections)
                        .and_then(|_| replace_file(&file, &c.bytes, "cbor.tmp"));
                    if let Err(e) = r {
                        tracing::warn!(section = %name, error = %e, "profile: cannot store the section");
                        return;
                    }
                }
                None => {
                    let _ = std::fs::remove_file(&file);
                }
            }
        }
        self.data.sections.insert(name.to_string(), entry);
        self.save();
    }

    fn save(&self) {
        let Some(dir) = &self.dir else { return };
        let r = serde_json::to_vec_pretty(&self.data)
            .map_err(std::io::Error::other)
            .and_then(|json| {
                std::fs::create_dir_all(dir)?;
                replace_file(&dir.join("state.json"), &json, "json.tmp")
            });
        if let Err(e) = r {
            tracing::warn!(dir = %dir.display(), error = %e, "profile: cannot store the sync state");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn section_validation() {
        let ok: toml::Value = toml::from_str("name = \"Work Mac\"\n").unwrap();
        assert!(validate_section(&ok).is_ok());
        let empty: toml::Value = toml::from_str("").unwrap();
        assert!(validate_section(&empty).is_ok());
        for bad in ["name = \"\"", "name = 3", "nam = \"x\"", "name = \"a\\nb\""] {
            let v: toml::Value = toml::from_str(bad).unwrap();
            assert!(validate_section(&v).is_err(), "{bad}");
        }
    }

    #[test]
    fn write_name_keeps_the_rest_of_the_file() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        let text = "# mine\n[link]\nhost_name = \"desk\" # comment\n\n[profile]\nname = \"Old\"\n\n[time]\nsync_interval_secs = 600\n";
        std::fs::write(&p, text).unwrap();
        write_name(&p, "Work \"Mac\"").unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.starts_with("# mine\n[link]\nhost_name = \"desk\" # comment"), "{written}");
        let c = Config::load(&p).unwrap();
        let s: ProfileSection = c.section("profile").unwrap();
        assert_eq!(s.name.as_deref(), Some("Work \"Mac\""));
        assert_eq!(c.time.sync_interval_secs, 600);
        // missing file and directory: created
        let p2 = t.path().join("sub/config.toml");
        write_name(&p2, "X").unwrap();
        let s: ProfileSection = Config::load(&p2).unwrap().section("profile").unwrap();
        assert_eq!(s.name.as_deref(), Some("X"));
        // an inline table we cannot rewrite: refused, file unchanged
        let p3 = t.path().join("inline.toml");
        let odd = "profile = { name = \"Y\" }\n";
        std::fs::write(&p3, odd).unwrap();
        assert!(write_name(&p3, "Z").is_err());
        assert_eq!(std::fs::read_to_string(&p3).unwrap(), odd);
    }

    #[test]
    fn state_survives_a_reopen_and_ignores_damage() {
        let t = tempfile::tempdir().unwrap();
        let cfg = t.path().join("config.toml");
        let host = HostId([7; 16]);
        let mut s = StateStore::open(&cfg, &host);
        assert!(s.dir().is_some());
        assert_eq!(s.confirmed(), (None, None));
        let c = SectionContent {
            bytes: vec![1, 2, 3],
            assets: vec![SectionAsset {
                remote: "/cache/wallpapers/ab".into(),
                sha256: [9; 32],
                size: 5,
                local: t.path().join("w.bin"),
            }],
        };
        s.set_section("theme", Some(&c));
        s.set_section("deck", None);
        s.set_confirmed(Some(Rev([1; 8])), Some(1234));
        let again = StateStore::open(&cfg, &host);
        assert_eq!(again.confirmed(), (Some(Rev([1; 8])), Some(1234)));
        let secs = again.sections();
        assert_eq!(secs.get("theme"), Some(&Some(c.clone())));
        assert_eq!(secs.get("deck"), Some(&None));
        // "no file" removes the stored bytes
        s.set_section("theme", None);
        assert!(!s.dir().unwrap().join("sections/theme.cbor").exists());
        assert_eq!(StateStore::open(&cfg, &host).sections().get("theme"), Some(&None));
        s.set_section("theme", Some(&c));
        // another host's directory is separate
        assert_eq!(StateStore::open(&cfg, &HostId([8; 16])).confirmed(), (None, None));
        // damaged section bytes are ignored
        let file = s.dir().unwrap().join("sections/theme.cbor");
        std::fs::write(&file, b"zzz").unwrap();
        assert_eq!(StateStore::open(&cfg, &host).sections().get("theme"), None);
        // no config directory: memory only, nothing written
        let none = StateStore::open(&t.path().join("missing/config.toml"), &host);
        assert!(none.dir().is_none());
        assert!(!t.path().join("missing").exists());
    }
}
