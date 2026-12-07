//! What the deck feature keeps on disk (contract README "Configuration and storage"), next to the
//! config file like the profile store: `<config dir>/deck/`
//!
//! * `config.json` — `{"v": 1, "rev": uint, "pages": [PageCfg]}` (the configuration with the
//!   `imported` marks and the rendered `icon` hashes; `state` is never stored here);
//! * `state.json` — `{"v": 1, "buttons": {id: ButtonState}}` (live state: toggles' on / off and what
//!   plugin types set);
//! * `log.jsonl` — the run log, one `LogEntry` per line, oldest first, the last 500;
//! * `images/<sha256>.png` — imported images; `icons/<sha256>` — rendered icon files (the section
//!   assets' `local`).
//!
//! Files are replaced through a temporary file renamed into place. A service whose config file's
//! directory does not exist (the in-process test harness) keeps the configuration, state and log
//! in memory and its image and icon files in a temporary directory removed when the service ends.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use m80_ipc::api::deck::{ButtonState, LogEntry, PageCfg};
use serde::{Deserialize, Serialize};

/// Entries the run log keeps.
pub const LOG_KEEP: usize = 500;

/// `config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    /// Format, 1.
    pub v: u32,
    /// The configuration's rev.
    pub rev: u64,
    /// The pages (buttons' `state` null).
    pub pages: Vec<PageCfg>,
}

impl Stored {
    /// The default configuration: one empty 4 x 4 page `main`, rev 0.
    pub fn default_config() -> Stored {
        Stored {
            v: 1,
            rev: 0,
            pages: vec![PageCfg {
                id: "main".into(),
                name: "Main".into(),
                cols: 4,
                rows: 4,
                buttons: vec![],
            }],
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StateFile {
    v: u32,
    #[serde(default)]
    buttons: std::collections::BTreeMap<String, ButtonState>,
}

/// Where the files are.
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    persist: bool,
}

impl Drop for Store {
    fn drop(&mut self) {
        if !self.persist {
            // our own temporary directory (memory mode)
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn replace_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.m80tmp"));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

impl Store {
    /// The store of a service whose config file is `config_path`; `files`: where a service without
    /// a config directory keeps its files (default: a new directory in the system's temp dir).
    pub fn open(config_path: &Path, files: Option<PathBuf>) -> Store {
        match config_path.parent().filter(|d| d.is_dir()) {
            Some(d) => Store {
                dir: d.join("deck"),
                persist: true,
            },
            None => Store::memory(files),
        }
    }

    /// A store that keeps everything in memory and its files in `dir` (default: a new temporary
    /// directory), removed when the store is dropped.
    pub fn memory(dir: Option<PathBuf>) -> Store {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = dir.unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "m80d-deck-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ))
        });
        Store {
            dir,
            persist: false,
        }
    }

    /// The directory (`<config dir>/deck`, or the temporary one).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// True when the configuration, state and log are kept on disk.
    pub fn persistent(&self) -> bool {
        self.persist
    }

    /// The rendered icon file `icons/<hex>`.
    pub fn icon_path(&self, hex: &str) -> PathBuf {
        self.dir.join("icons").join(hex)
    }

    /// The imported image `images/<hex>.png`.
    pub fn image_path(&self, hex: &str) -> PathBuf {
        self.dir.join("images").join(format!("{hex}.png"))
    }

    /// Writes an icon file (if it is not there yet).
    pub fn write_icon(&self, hex: &str, bytes: &[u8]) -> std::io::Result<()> {
        let p = self.icon_path(hex);
        if std::fs::metadata(&p).is_ok_and(|m| m.len() == bytes.len() as u64) {
            return Ok(());
        }
        replace_file(&p, bytes)
    }

    /// Writes an image (if it is not there yet).
    pub fn write_image(&self, hex: &str, png: &[u8]) -> std::io::Result<()> {
        let p = self.image_path(hex);
        if std::fs::metadata(&p).is_ok_and(|m| m.len() == png.len() as u64) {
            return Ok(());
        }
        replace_file(&p, png)
    }

    /// The image `hex`, if held.
    pub fn read_image(&self, hex: &str) -> Option<Vec<u8>> {
        std::fs::read(self.image_path(hex)).ok()
    }

    /// True if the image `hex` is held.
    pub fn has_image(&self, hex: &str) -> bool {
        self.image_path(hex).is_file()
    }

    /// Loads `config.json`: None when there is none (or in memory mode); Err(why) when it is
    /// unreadable, after renaming it to `config.json.bad`.
    pub fn load_config(&self) -> Result<Option<Stored>, String> {
        if !self.persist {
            return Ok(None);
        }
        let p = self.dir.join("config.json");
        let bytes = match std::fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(self.set_aside(&p, e.to_string())),
        };
        match serde_json::from_slice::<Stored>(&bytes) {
            Ok(s) if s.v == 1 => Ok(Some(s)),
            Ok(s) => Err(self.set_aside(&p, format!("format {}", s.v))),
            Err(e) => Err(self.set_aside(&p, e.to_string())),
        }
    }

    /// Keeps an unusable `config.json` as `config.json.bad`; returns `why`.
    pub fn set_aside(&self, p: &Path, why: String) -> String {
        let _ = std::fs::rename(p, self.dir.join("config.json.bad"));
        why
    }

    /// The path of `config.json` (in memory mode it is never written).
    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    /// Writes `config.json`.
    pub fn save_config(&self, s: &Stored) -> std::io::Result<()> {
        if !self.persist {
            return Ok(());
        }
        let data = serde_json::to_vec_pretty(s).map_err(std::io::Error::other)?;
        replace_file(&self.config_path(), &data)
    }

    /// Loads `state.json` (empty when absent or unreadable).
    pub fn load_state(&self) -> std::collections::BTreeMap<String, ButtonState> {
        if !self.persist {
            return Default::default();
        }
        std::fs::read(self.dir.join("state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<StateFile>(&b).ok())
            .map(|f| f.buttons)
            .unwrap_or_default()
    }

    /// Writes `state.json`.
    pub fn save_state(
        &self,
        live: &std::collections::BTreeMap<String, ButtonState>,
    ) -> std::io::Result<()> {
        if !self.persist {
            return Ok(());
        }
        let f = StateFile {
            v: 1,
            buttons: live.clone(),
        };
        let data = serde_json::to_vec_pretty(&f).map_err(std::io::Error::other)?;
        replace_file(&self.dir.join("state.json"), &data)
    }

    fn log_path(&self) -> PathBuf {
        self.dir.join("log.jsonl")
    }

    /// Loads the log, oldest first, at most the last [`LOG_KEEP`] (lines that do not parse are
    /// skipped).
    pub fn load_log(&self) -> Vec<LogEntry> {
        if !self.persist {
            return Vec::new();
        }
        let Ok(text) = std::fs::read_to_string(self.log_path()) else {
            return Vec::new();
        };
        let mut v: Vec<LogEntry> = text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        if v.len() > LOG_KEEP {
            v.drain(..v.len() - LOG_KEEP);
        }
        v
    }

    /// Appends one entry.
    pub fn append_log(&self, e: &LogEntry) -> std::io::Result<()> {
        use std::io::Write;
        if !self.persist {
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)?;
        let line = serde_json::to_string(e).map_err(std::io::Error::other)?;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.log_path())?;
        writeln!(f, "{line}")
    }

    /// Rewrites the log with `entries` (oldest first).
    pub fn rewrite_log<'a>(
        &self,
        entries: impl Iterator<Item = &'a LogEntry>,
    ) -> std::io::Result<()> {
        if !self.persist {
            return Ok(());
        }
        let mut data = String::new();
        for e in entries {
            data.push_str(&serde_json::to_string(e).map_err(std::io::Error::other)?);
            data.push('\n');
        }
        replace_file(&self.log_path(), data.as_bytes())
    }

    /// Removes the log file.
    pub fn clear_log(&self) -> std::io::Result<()> {
        if !self.persist {
            return Ok(());
        }
        match std::fs::remove_file(self.log_path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Removes rendered icon files that `keep` does not name; returns how many.
    pub fn remove_icons_except(&self, keep: &[String]) -> usize {
        let Ok(rd) = std::fs::read_dir(self.dir.join("icons")) else {
            return 0;
        };
        let mut n = 0;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !keep.contains(&name) && e.path().is_file() && std::fs::remove_file(e.path()).is_ok()
            {
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: u64) -> LogEntry {
        LogEntry {
            t_ms: n,
            button: None,
            label: String::new(),
            page: None,
            action: None,
            source: "test".into(),
            ok: true,
            result: "ok".into(),
            detail: String::new(),
            ms: Some(1),
        }
    }

    #[test]
    fn files_live_next_to_the_config_file() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("config.toml"), None);
        assert!(s.persistent());
        assert_eq!(s.dir(), d.path().join("deck"));
        assert_eq!(s.load_config(), Ok(None));
        let mut c = Stored::default_config();
        c.rev = 3;
        s.save_config(&c).unwrap();
        assert_eq!(s.load_config(), Ok(Some(c)));
        let leftovers: Vec<_> = std::fs::read_dir(s.dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(leftovers, ["config.json"], "no temporary file left");
        let mut live = std::collections::BTreeMap::new();
        live.insert(
            "lights".to_string(),
            ButtonState {
                on: Some(true),
                ..ButtonState::default()
            },
        );
        s.save_state(&live).unwrap();
        assert_eq!(s.load_state(), live);
        for n in 0..3 {
            s.append_log(&entry(n)).unwrap();
        }
        assert_eq!(s.load_log().len(), 3);
        s.clear_log().unwrap();
        assert!(s.load_log().is_empty());
        s.clear_log().unwrap();
    }

    #[test]
    fn an_unreadable_config_is_kept_as_bad() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("config.toml"), None);
        std::fs::create_dir_all(s.dir()).unwrap();
        std::fs::write(s.config_path(), b"{not json").unwrap();
        assert!(s.load_config().is_err());
        assert!(s.dir().join("config.json.bad").is_file());
        assert!(!s.config_path().exists());
    }

    #[test]
    fn without_a_config_directory_files_go_to_a_temporary_directory_removed_at_the_end() {
        let s = Store::open(Path::new("/nonexistent-m80-dir/config.toml"), None);
        assert!(!s.persistent());
        let dir = s.dir().to_path_buf();
        assert!(dir.starts_with(std::env::temp_dir()));
        s.write_icon(&"ab".repeat(32), b"M80I").unwrap();
        assert!(s.icon_path(&"ab".repeat(32)).is_file());
        s.save_config(&Stored::default_config()).unwrap();
        assert!(!s.config_path().exists(), "kept in memory");
        drop(s);
        assert!(!dir.exists());
    }

    #[test]
    fn unreferenced_icons_are_removed() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("config.toml"), None);
        let (a, b) = ("aa".repeat(32), "bb".repeat(32));
        s.write_icon(&a, b"1").unwrap();
        s.write_icon(&b, b"2").unwrap();
        assert_eq!(s.remove_icons_except(std::slice::from_ref(&a)), 1);
        assert!(s.icon_path(&a).is_file() && !s.icon_path(&b).exists());
    }
}
