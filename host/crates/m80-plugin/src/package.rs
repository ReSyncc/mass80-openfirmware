//! Local plugin package directories.
//!
//! [`Package::load`] validates a directory: `manifest.json` parses, declared wasm files exist, the
//! tree has no symlinks, file names are portable, and size limits hold. Hidden entries (names
//! starting with `.`, e.g. `.DS_Store`, `.git`) are skipped. The host half (`host_wasm`) is marked
//! as host-only and is never uploaded to the device.

use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::{valid_relative_path, Manifest, ManifestError};

/// Maximum number of files in a package.
pub const MAX_FILES: usize = 256;
/// Maximum total package size in bytes.
pub const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum directory depth.
pub const MAX_DEPTH: usize = 8;
/// Device directory that holds plugin packages.
pub const DEVICE_PLUGINS_DIR: &str = "/plugins";

/// One file in a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    /// Path relative to the package root, `/`-separated.
    pub rel_path: String,
    /// Absolute local path.
    pub local: PathBuf,
    /// Size in bytes.
    pub size: u64,
    /// False for host-only files (the host half), which stay on the computer.
    pub upload: bool,
}

/// A validated package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Package root directory.
    pub dir: PathBuf,
    /// Parsed manifest.
    pub manifest: Manifest,
    /// All files, sorted by `rel_path`.
    pub files: Vec<PackageFile>,
}

/// Package validation problems.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackageError {
    /// Filesystem error.
    #[error("{path}: {msg}")]
    Io {
        /// Path involved.
        path: String,
        /// OS error message.
        msg: String,
    },
    /// No `manifest.json` in the directory.
    #[error("{0} has no manifest.json")]
    NoManifest(String),
    /// Manifest invalid.
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    /// A file declared in the manifest does not exist.
    #[error("manifest references missing file {0:?}")]
    MissingFile(String),
    /// Symlinks are not allowed.
    #[error("symlinks are not allowed in packages: {0}")]
    Symlink(String),
    /// A file name is not portable (non-UTF-8, backslash, ...).
    #[error("unsupported file name: {0}")]
    BadFileName(String),
    /// Too many files or directories nested too deep.
    #[error("package exceeds limits ({0})")]
    Limits(String),
}

fn io_err(path: &Path, e: std::io::Error) -> PackageError {
    PackageError::Io {
        path: path.display().to_string(),
        msg: e.to_string(),
    }
}

impl Package {
    /// Validates the package in `dir`.
    pub fn load(dir: &Path) -> Result<Package, PackageError> {
        let manifest_path = dir.join("manifest.json");
        let json = match fs::read_to_string(&manifest_path) {
            Ok(j) => j,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(PackageError::NoManifest(dir.display().to_string()))
            }
            Err(e) => return Err(io_err(&manifest_path, e)),
        };
        let manifest = Manifest::parse(&json)?;
        let mut files = Vec::new();
        walk(dir, "", 0, &mut files)?;
        files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        let total: u64 = files.iter().map(|f| f.size).sum();
        if files.len() > MAX_FILES {
            return Err(PackageError::Limits(format!(
                "{} files, max {MAX_FILES}",
                files.len()
            )));
        }
        if total > MAX_TOTAL_BYTES {
            return Err(PackageError::Limits(format!(
                "{total} bytes, max {MAX_TOTAL_BYTES}"
            )));
        }
        for wasm in [&manifest.device_wasm, &manifest.host_wasm]
            .into_iter()
            .flatten()
        {
            if !files.iter().any(|f| &f.rel_path == wasm) {
                return Err(PackageError::MissingFile(wasm.clone()));
            }
        }
        if let Some(host) = &manifest.host_wasm {
            for f in files.iter_mut().filter(|f| &f.rel_path == host) {
                f.upload = false;
            }
        }
        Ok(Package {
            dir: dir.to_path_buf(),
            manifest,
            files,
        })
    }

    /// Device directory for this plugin, `/plugins/<id>`.
    pub fn device_dir(&self) -> String {
        format!("{DEVICE_PLUGINS_DIR}/{}", self.manifest.id)
    }

    /// Files to upload to the device.
    pub fn device_files(&self) -> impl Iterator<Item = &PackageFile> {
        self.files.iter().filter(|f| f.upload)
    }

    /// Device directories that must exist before uploading (parents first, excluding
    /// `/plugins/<id>` itself).
    pub fn device_subdirs(&self) -> Vec<String> {
        let mut dirs: Vec<String> = Vec::new();
        for f in self.device_files() {
            let mut acc = String::new();
            let comps: Vec<&str> = f.rel_path.split('/').collect();
            for c in &comps[..comps.len() - 1] {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(c);
                let d = format!("{}/{acc}", self.device_dir());
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
        }
        dirs
    }
}

fn walk(
    dir: &Path,
    prefix: &str,
    depth: usize,
    out: &mut Vec<PackageFile>,
) -> Result<(), PackageError> {
    if depth > MAX_DEPTH {
        return Err(PackageError::Limits(format!(
            "nesting deeper than {MAX_DEPTH}"
        )));
    }
    let rd = fs::read_dir(dir).map_err(|e| io_err(dir, e))?;
    for entry in rd {
        let entry = entry.map_err(|e| io_err(dir, e))?;
        let path = entry.path();
        let name = entry
            .file_name()
            .into_string()
            .map_err(|n| PackageError::BadFileName(n.to_string_lossy().into_owned()))?;
        if name.starts_with('.') {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if !valid_relative_path(&rel) || name.contains(['/', ':', '*', '?', '"', '<', '>', '|']) {
            return Err(PackageError::BadFileName(rel));
        }
        let meta = fs::symlink_metadata(&path).map_err(|e| io_err(&path, e))?;
        if meta.file_type().is_symlink() {
            return Err(PackageError::Symlink(rel));
        }
        if meta.is_dir() {
            walk(&path, &rel, depth + 1, out)?;
        } else if meta.is_file() {
            if out.len() >= MAX_FILES {
                return Err(PackageError::Limits(format!("more than {MAX_FILES} files")));
            }
            out.push(PackageFile {
                rel_path: rel,
                local: path,
                size: meta.len(),
                upload: true,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, content: &[u8]) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn manifest(extra: &str) -> String {
        format!(r#"{{"id":"demo","name":"Demo","version":"1.0.0"{extra}}}"#)
    }

    #[test]
    fn loads_package_and_marks_host_half() {
        let t = tempfile::tempdir().unwrap();
        write(
            t.path(),
            "manifest.json",
            manifest(r#","device_wasm":"device.wasm","host_wasm":"host.wasm""#).as_bytes(),
        );
        write(t.path(), "device.wasm", b"\0asm");
        write(t.path(), "host.wasm", b"\0asm");
        write(t.path(), "assets/img/bg.png", b"png");
        write(t.path(), ".DS_Store", b"junk");
        let p = Package::load(t.path()).unwrap();
        let rels: Vec<_> = p.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(
            rels,
            vec![
                "assets/img/bg.png",
                "device.wasm",
                "host.wasm",
                "manifest.json"
            ]
        );
        let up: Vec<_> = p.device_files().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(
            up,
            vec!["assets/img/bg.png", "device.wasm", "manifest.json"]
        );
        assert_eq!(p.device_dir(), "/plugins/demo");
        assert_eq!(
            p.device_subdirs(),
            vec!["/plugins/demo/assets", "/plugins/demo/assets/img"]
        );
    }

    #[test]
    fn missing_manifest_or_declared_file() {
        let t = tempfile::tempdir().unwrap();
        assert!(matches!(
            Package::load(t.path()),
            Err(PackageError::NoManifest(_))
        ));
        write(
            t.path(),
            "manifest.json",
            manifest(r#","device_wasm":"device.wasm""#).as_bytes(),
        );
        assert_eq!(
            Package::load(t.path()),
            Err(PackageError::MissingFile("device.wasm".into()))
        );
    }

    #[test]
    fn invalid_manifest_is_reported() {
        let t = tempfile::tempdir().unwrap();
        write(
            t.path(),
            "manifest.json",
            br#"{"id":"Bad Id","name":"n","version":"1.0.0"}"#,
        );
        assert!(matches!(
            Package::load(t.path()),
            Err(PackageError::Manifest(ManifestError::InvalidId(_)))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "manifest.json", manifest("").as_bytes());
        std::os::unix::fs::symlink("/etc/hosts", t.path().join("evil")).unwrap();
        assert!(matches!(
            Package::load(t.path()),
            Err(PackageError::Symlink(_))
        ));
    }

    #[test]
    fn rejects_unportable_names() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "manifest.json", manifest("").as_bytes());
        write(t.path(), "what?.txt", b"x");
        assert!(matches!(
            Package::load(t.path()),
            Err(PackageError::BadFileName(_))
        ));
    }
}
