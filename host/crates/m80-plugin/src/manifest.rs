//! `manifest.json` — plugin metadata.
//!
//! ```json
//! {
//!   "id": "dev.example.clock",
//!   "name": "Big Clock",
//!   "version": "1.2.0",
//!   "description": "optional",
//!   "author": "optional",
//!   "device_wasm": "device.wasm",
//!   "host_wasm": "host.wasm",
//!   "permissions": ["stats", "time"]
//! }
//! ```
//!
//! Rules:
//!
//! * `id`: 1–64 chars of `[a-z0-9._-]`, starting and ending with `[a-z0-9]`. It is the directory
//!   name under `/plugins/` on the device.
//! * `name`: 1–64 chars, no control characters.
//! * `version`: `MAJOR.MINOR.PATCH` with optional `-prerelease` / `+build` (SemVer 2.0 shape).
//! * `device_wasm` / `host_wasm`: optional relative `/`-separated paths inside the package ending
//!   in `.wasm`, no `..`, at most 128 bytes.
//! * `permissions`: names from [`Permission`]. Unknown permissions are rejected: the host must not
//!   run code that asks for capabilities it does not understand.
//! * Unknown top-level keys are ignored (forward compatibility).

use serde::{Deserialize, Serialize};

/// Capabilities a plugin's host half may request. This is the v0 vocabulary; the WASM runtime will
/// expose host functions only for granted permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Read host system statistics (CPU, memory, network, temperatures).
    Stats,
    /// Read host wall-clock time and time zone.
    Time,
    /// Make outbound network requests from the host half.
    Network,
    /// Read now-playing media metadata / send media control commands.
    Media,
    /// Read host notifications.
    Notifications,
    /// Synthesize keyboard/media-key input on the host.
    Input,
    /// List running processes / the foreground application.
    Processes,
}

impl Permission {
    /// All known permissions.
    pub const ALL: &'static [Permission] = &[
        Permission::Stats,
        Permission::Time,
        Permission::Network,
        Permission::Media,
        Permission::Notifications,
        Permission::Input,
        Permission::Processes,
    ];

    /// Wire/manifest name.
    pub fn as_str(self) -> &'static str {
        match self {
            Permission::Stats => "stats",
            Permission::Time => "time",
            Permission::Network => "network",
            Permission::Media => "media",
            Permission::Notifications => "notifications",
            Permission::Input => "input",
            Permission::Processes => "processes",
        }
    }

    /// Parses a manifest name.
    pub fn parse(s: &str) -> Option<Permission> {
        Permission::ALL.iter().copied().find(|p| p.as_str() == s)
    }
}

/// A validated manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Manifest {
    /// Plugin id (directory name on the device).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Version string.
    pub version: String,
    /// Optional description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional author.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Relative path of the device half.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_wasm: Option<String>,
    /// Relative path of the host half.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_wasm: Option<String>,
    /// Requested permissions (deduplicated, sorted).
    pub permissions: Vec<Permission>,
}

#[derive(Deserialize)]
struct RawManifest {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    device_wasm: Option<String>,
    #[serde(default)]
    host_wasm: Option<String>,
    #[serde(default)]
    permissions: Vec<String>,
}

/// Manifest problems.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    /// Not valid JSON or missing required keys / wrong types.
    #[error("manifest.json is malformed: {0}")]
    Malformed(String),
    /// `id` violates the naming rule.
    #[error("invalid plugin id {0:?}: use 1-64 chars of [a-z0-9._-], starting and ending with a letter or digit")]
    InvalidId(String),
    /// `name` is empty, too long or has control characters.
    #[error("invalid plugin name {0:?}")]
    InvalidName(String),
    /// `version` is not SemVer-shaped.
    #[error("invalid version {0:?}: expected MAJOR.MINOR.PATCH[-pre][+build]")]
    InvalidVersion(String),
    /// A wasm path is invalid.
    #[error(
        "invalid {field} path {path:?}: must be a relative path inside the package ending in .wasm"
    )]
    InvalidWasmPath {
        /// `device_wasm` or `host_wasm`.
        field: &'static str,
        /// The offending value.
        path: String,
    },
    /// An unknown permission was requested.
    #[error("unknown permission {0:?}")]
    UnknownPermission(String),
}

impl Manifest {
    /// Parses and validates `manifest.json` contents.
    pub fn parse(json: &str) -> Result<Manifest, ManifestError> {
        let raw: RawManifest =
            serde_json::from_str(json).map_err(|e| ManifestError::Malformed(e.to_string()))?;
        if !valid_id(&raw.id) {
            return Err(ManifestError::InvalidId(raw.id));
        }
        let name_ok = !raw.name.trim().is_empty()
            && raw.name.chars().count() <= 64
            && !raw.name.chars().any(char::is_control);
        if !name_ok {
            return Err(ManifestError::InvalidName(raw.name));
        }
        if !valid_version(&raw.version) {
            return Err(ManifestError::InvalidVersion(raw.version));
        }
        for (field, path) in [
            ("device_wasm", &raw.device_wasm),
            ("host_wasm", &raw.host_wasm),
        ] {
            if let Some(p) = path {
                if !valid_wasm_path(p) {
                    return Err(ManifestError::InvalidWasmPath {
                        field,
                        path: p.clone(),
                    });
                }
            }
        }
        let mut permissions = raw
            .permissions
            .iter()
            .map(|p| {
                Permission::parse(p).ok_or_else(|| ManifestError::UnknownPermission(p.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        permissions.sort();
        permissions.dedup();
        Ok(Manifest {
            id: raw.id,
            name: raw.name,
            version: raw.version,
            description: raw.description,
            author: raw.author,
            device_wasm: raw.device_wasm,
            host_wasm: raw.host_wasm,
            permissions,
        })
    }

    /// True if the package has a device half.
    pub fn has_device(&self) -> bool {
        self.device_wasm.is_some()
    }

    /// True if the package has a host half.
    pub fn has_host(&self) -> bool {
        self.host_wasm.is_some()
    }
}

/// Plugin id rule (see module docs).
pub fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    let edge = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    !b.is_empty()
        && b.len() <= 64
        && edge(b[0])
        && edge(b[b.len() - 1])
        && b.iter()
            .all(|&c| edge(c) || c == b'.' || c == b'_' || c == b'-')
        && !id.contains("..")
}

fn valid_version(v: &str) -> bool {
    let core = v.split(['-', '+']).next().unwrap_or("");
    let rest = &v[core.len()..];
    let parts: Vec<&str> = core.split('.').collect();
    let num_ok = |p: &&str| {
        !p.is_empty()
            && p.bytes().all(|c| c.is_ascii_digit())
            && (p.len() == 1 || !p.starts_with('0'))
    };
    let suffix_ok = rest.is_empty()
        || (rest.len() > 1
            && rest[1..]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'+'));
    parts.len() == 3 && parts.iter().all(num_ok) && suffix_ok && v.len() <= 64
}

/// Relative package path ending in `.wasm`.
fn valid_wasm_path(p: &str) -> bool {
    valid_relative_path(p) && p.ends_with(".wasm") && p.len() <= 128
}

/// Relative, `/`-separated, no empty/`.`/`..` components, no backslashes.
pub fn valid_relative_path(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains('\0')
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{
        "id": "dev.example.clock",
        "name": "Big Clock",
        "version": "1.2.0-beta.1+42",
        "device_wasm": "device.wasm",
        "host_wasm": "bin/host.wasm",
        "permissions": ["time", "stats", "time"],
        "future_field": {"anything": [1, 2, 3]}
    }"#;

    #[test]
    fn parses_valid_manifest_and_ignores_unknown_keys() {
        let m = Manifest::parse(GOOD).unwrap();
        assert_eq!(m.id, "dev.example.clock");
        assert_eq!(m.permissions, vec![Permission::Stats, Permission::Time]);
        assert!(m.has_device());
        assert!(m.has_host());
        let minimal = Manifest::parse(r#"{"id":"x","name":"X","version":"0.0.1"}"#).unwrap();
        assert!(!minimal.has_device() && !minimal.has_host());
        assert!(minimal.permissions.is_empty());
    }

    #[test]
    fn rejects_bad_ids() {
        for id in ["", "A", "-x", "x-", "a..b", "a/b", "über", &"a".repeat(65)] {
            let j = format!(r#"{{"id":{id:?},"name":"n","version":"1.0.0"}}"#);
            assert!(
                matches!(Manifest::parse(&j), Err(ManifestError::InvalidId(_))),
                "{id}"
            );
        }
        for id in ["a", "a.b", "a_b-c.9", "0"] {
            assert!(valid_id(id), "{id}");
        }
    }

    #[test]
    fn rejects_bad_versions_names_paths_permissions() {
        for v in ["1", "1.0", "1.0.0.0", "01.0.0", "1.0.0-", "a.b.c", "1.0.0 "] {
            let j = format!(r#"{{"id":"x","name":"n","version":{v:?}}}"#);
            assert!(
                matches!(Manifest::parse(&j), Err(ManifestError::InvalidVersion(_))),
                "{v}"
            );
        }
        let j = r#"{"id":"x","name":"  ","version":"1.0.0"}"#;
        assert!(matches!(
            Manifest::parse(j),
            Err(ManifestError::InvalidName(_))
        ));
        for p in ["/abs.wasm", "../x.wasm", "a//b.wasm", "x.txt", "a\\b.wasm"] {
            let j = format!(r#"{{"id":"x","name":"n","version":"1.0.0","device_wasm":{p:?}}}"#);
            assert!(
                matches!(
                    Manifest::parse(&j),
                    Err(ManifestError::InvalidWasmPath {
                        field: "device_wasm",
                        ..
                    })
                ),
                "{p}"
            );
        }
        let j = r#"{"id":"x","name":"n","version":"1.0.0","permissions":["root"]}"#;
        assert_eq!(
            Manifest::parse(j),
            Err(ManifestError::UnknownPermission("root".into()))
        );
        assert!(matches!(
            Manifest::parse(r#"{"id":"x"}"#),
            Err(ManifestError::Malformed(_))
        ));
        assert!(matches!(
            Manifest::parse("not json"),
            Err(ManifestError::Malformed(_))
        ));
    }

    #[test]
    fn permission_names_round_trip() {
        for p in Permission::ALL {
            assert_eq!(Permission::parse(p.as_str()), Some(*p));
            assert_eq!(
                serde_json::to_string(p).unwrap(),
                format!("\"{}\"", p.as_str())
            );
        }
    }
}
