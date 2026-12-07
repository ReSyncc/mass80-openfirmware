//! The app's own state file `lifecycle.json` in its config directory (README "Start at login is on by
//! default"): the first-run marker, the pending notice and the acknowledged incident.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::types::Notice;

/// What the first run did about the login item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginItemDefault {
    Enabled,
    AlreadyOn,
    Blocked,
    Unsupported,
    Failed,
    Unknown,
}

/// `lifecycle.json`, version 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateFile {
    pub v: u32,
    /// When the first run happened (null after a damaged file was replaced).
    pub first_run_ms: Option<u64>,
    pub login_item_default: LoginItemDefault,
    pub notice: Option<Notice>,
    /// The pid of the run whose incident found at start was dismissed.
    pub incident_ack_pid: Option<u32>,
}

impl StateFile {
    /// The file a damaged one is replaced with (a first run counted as done; nothing enabled).
    pub fn replacement() -> StateFile {
        StateFile {
            v: 1,
            first_run_ms: None,
            login_item_default: LoginItemDefault::Unknown,
            notice: None,
            incident_ack_pid: None,
        }
    }
}

/// What reading the file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    /// No file: the first run on this computer.
    Absent,
    Valid(StateFile),
    /// Present but unreadable or malformed: counted as a first run already done.
    Damaged,
}

/// Reads `path`.
pub fn load(path: &Path) -> Loaded {
    match std::fs::read(path) {
        // No file there (also when a file is where its directory should be).
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Loaded::Absent
        }
        Err(_) => Loaded::Damaged,
        Ok(bytes) => match serde_json::from_slice::<StateFile>(&bytes) {
            Ok(f) if f.v == 1 => Loaded::Valid(f),
            _ => Loaded::Damaged,
        },
    }
}

/// Writes `path` atomically (a temporary file next to it, then a rename), creating the directory.
pub fn store(path: &Path, f: &StateFile) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no directory"))?;
    std::fs::create_dir_all(dir)?;
    let mut text = serde_json::to_string_pretty(f).map_err(io::Error::other)?;
    text.push('\n');
    let tmp = dir.join(".lifecycle.json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}
