//! Service configuration (`config.toml`).
//!
//! Location: `--config PATH`, else `$M80D_CONFIG`, else the platform config directory
//! (`~/Library/Application Support/dev.m80.m80d/config.toml` on macOS,
//! `~/.config/m80d/config.toml` on Linux, `%APPDATA%\m80\m80d\config\config.toml` on Windows).
//! A missing file means "all defaults". Unknown keys are rejected so typos are caught.
//!
//! ```toml
//! [link]
//! endpoint = "auto"            # "auto" | "tcp://127.0.0.1:7880" | "serial:///dev/cu.usbmodem1101" | "COM3"
//! usb_vid = 0x303A             # Espressif's generic TinyUSB CDC id, kept by m80fw: shared with the stock
//! usb_pid = 0x4001             #   firmware and every esp_tinyusb device, hence also usb_product
//! usb_product = "MASS80 Screen (m80fw)"  # USB product string `auto` requires; "" = VID/PID only
//! baud = 115200                # ignored by USB CDC-ACM, required by the OS API
//! request_timeout_ms = 2000
//! retries = 2
//! keepalive_secs = 10          # 1..=10 (PROTOCOL: PING at least every 10 s when idle); 0 disables (not recommended)
//! backoff_max_secs = 30
//! host_id = ""                 # 32 hex digits identifying this computer to the device; "" = generate
//!                              # once on first `m80d run` and save it here
//! host_name = ""               # computer name sent in HELLO; "" = the OS host name
//!
//! [stats]
//! enabled = true
//! default_interval_ms = 1000   # used until the device sends SUBSCRIBE
//! min_interval_ms = 250        # lower bound for device-requested intervals
//! temperatures = true
//!
//! [time]
//! sync_interval_secs = 3600
//!
//! [ipc]
//! path = ""                    # override the socket / pipe path
//!
//! [log]
//! level = "info"               # e.g. "info,m80_link=debug"
//!
//! [plugins]
//! store_dir = ""               # local plugin store (default: <data dir>/plugins)
//! ```
//!
//! Features may own further sections (`[<feature>]`): they declare them as a
//! [`ConfigSection`](crate::feature::ConfigSection) in their module, `validate` checks them, and
//! the feature reads its typed section with [`Config::section`]. A section no registered feature
//! owns is rejected like any unknown key.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use m80_link::{Endpoint, UsbFilter, UsbId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Environment variable overriding the config path.
pub const ENV_CONFIG: &str = "M80D_CONFIG";

/// Whole configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    /// Device link.
    pub link: LinkSection,
    /// System stats.
    pub stats: StatsSection,
    /// Time sync.
    pub time: TimeSection,
    /// Local IPC.
    pub ipc: IpcSection,
    /// Logging.
    pub log: LogSection,
    /// Plugins.
    pub plugins: PluginsSection,
    /// Sections owned by features (`[<feature>]`), checked by [`Config::validate`] against the
    /// feature registry; read them with [`Config::section`].
    #[serde(flatten)]
    pub features: BTreeMap<String, toml::Value>,
}

/// `[link]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkSection {
    /// Endpoint string (see [`Endpoint`]).
    pub endpoint: String,
    /// USB vendor id for `auto`.
    pub usb_vid: u16,
    /// USB product id for `auto`.
    pub usb_pid: u16,
    /// USB product string `auto` requires (exact); empty = VID/PID only.
    pub usb_product: String,
    /// Serial baud rate.
    pub baud: u32,
    /// Per-attempt request timeout.
    pub request_timeout_ms: u64,
    /// Retries after the first attempt.
    pub retries: u32,
    /// Keepalive period; 0 disables.
    pub keepalive_secs: u64,
    /// Reconnect backoff cap.
    pub backoff_max_secs: u64,
    /// Stable per-install id sent as HELLO `host_id` (32 hex digits); empty = not yet generated
    /// (see [`Config::ensure_host_id`]).
    pub host_id: String,
    /// Computer name sent as HELLO `host_name`; empty = the OS host name.
    pub host_name: String,
}

impl Default for LinkSection {
    fn default() -> Self {
        let usb = UsbId::default();
        LinkSection {
            endpoint: "auto".into(),
            usb_vid: usb.vid,
            usb_pid: usb.pid,
            usb_product: m80_link::transport::M80FW_USB_PRODUCT.into(),
            baud: 115_200,
            request_timeout_ms: 2000,
            retries: 2,
            keepalive_secs: 10,
            backoff_max_secs: 30,
            host_id: String::new(),
            host_name: String::new(),
        }
    }
}

/// `[stats]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatsSection {
    /// Push stats at all.
    pub enabled: bool,
    /// Cadence before the device subscribes.
    pub default_interval_ms: u32,
    /// Lower bound for device-requested intervals (protects against busy loops).
    pub min_interval_ms: u32,
    /// Read temperature sensors.
    pub temperatures: bool,
}

impl Default for StatsSection {
    fn default() -> Self {
        StatsSection {
            enabled: true,
            default_interval_ms: m80_proto::chan::system::DEFAULT_INTERVAL_MS,
            min_interval_ms: 250,
            temperatures: true,
        }
    }
}

/// `[time]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TimeSection {
    /// Periodic TIME_SET interval.
    pub sync_interval_secs: u64,
}

impl Default for TimeSection {
    fn default() -> Self {
        TimeSection {
            sync_interval_secs: 3600,
        }
    }
}

/// `[ipc]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct IpcSection {
    /// Socket / pipe path override ("" = default).
    pub path: String,
}

/// `[log]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogSection {
    /// `tracing` target filter, e.g. `info,m80_link=debug`.
    pub level: String,
}

impl Default for LogSection {
    fn default() -> Self {
        LogSection {
            level: "info".into(),
        }
    }
}

/// `[plugins]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct PluginsSection {
    /// Local plugin store directory override ("" = default).
    pub store_dir: String,
}

/// Configuration problems.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// File could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// Path.
        path: String,
        /// OS error.
        source: std::io::Error,
    },
    /// TOML syntax or schema error.
    #[error("invalid config {path}: {msg}")]
    Parse {
        /// Path.
        path: String,
        /// Parser message.
        msg: String,
        /// The 1-based line the parser points at (its error span), when it has one.
        line: Option<u32>,
    },
    /// A value is out of range.
    #[error("invalid config: {0}")]
    Invalid(String),
}

/// Why a config file cannot be used, located for people (the exit record of `m80d run` and
/// `m80d diagnose`, `docs/contracts/lifecycle/` README "The exit record"): [`Config::load_located`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFailure {
    /// The error's full text (no trailing newline), naming the file.
    pub message: String,
    /// The config file.
    pub file: String,
    /// The 1-based line of the mistake: a TOML error's span, or the line of the key (or section)
    /// a validation error names when it can be found; None otherwise.
    pub line: Option<u32>,
}

impl std::fmt::Display for ConfigFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// The 1-based line of byte offset `at` in `text`.
fn line_of(text: &str, at: usize) -> u32 {
    let at = at.min(text.len());
    let n = text.as_bytes()[..at]
        .iter()
        .filter(|b| **b == b'\n')
        .count();
    u32::try_from(n + 1).unwrap_or(u32::MAX)
}

/// The line a validation message is about, found in the file's text: `[name]: …` and
/// "unknown field `name` …" (a section) point at its `[name]` header; `section.key …` at the key's
/// line inside `[section]`. None when the message names nothing that can be found.
fn validation_line(text: &str, msg: &str) -> Option<u32> {
    let (section, key) = if let Some(rest) = msg.strip_prefix('[') {
        (rest.split_once(']')?.0, None)
    } else if let Some(rest) = msg.strip_prefix("unknown field `") {
        (rest.split_once('`')?.0, None)
    } else {
        let first = msg.split_whitespace().next()?;
        let (s, k) = first.split_once('.')?;
        (s, Some(k))
    };
    let mut current: Option<&str> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let n = u32::try_from(i + 1).ok()?;
        if let Some(h) = line.strip_prefix('[').filter(|l| !l.starts_with('[')) {
            let name = h.split(']').next().unwrap_or("").trim();
            current = Some(name).filter(|n| !n.is_empty());
            if key.is_none() && current == Some(section) {
                return Some(n);
            }
            continue;
        }
        if let (Some(k), Some(cur)) = (key, current) {
            if cur == section {
                let rest = line.strip_prefix(k).map(str::trim_start);
                if rest.is_some_and(|r| r.starts_with('=')) {
                    return Some(n);
                }
            }
        }
    }
    None
}

impl Config {
    /// Parses TOML text and validates it.
    pub fn parse(text: &str, origin: &str) -> Result<Config, ConfigError> {
        let cfg: Config =
            toml::from_str(text).map_err(|e: toml::de::Error| ConfigError::Parse {
                path: origin.into(),
                line: e.span().map(|s| line_of(text, s.start)),
                msg: e.to_string(),
            })?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// [`Config::load`], with a failure located for people ([`ConfigFailure`]): what `m80d run`
    /// puts in its exit record and `m80d diagnose` reports. A missing file yields defaults.
    pub fn load_located(path: &Path) -> Result<Config, ConfigFailure> {
        let file = path.display().to_string();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => {
                let e = ConfigError::Read {
                    path: file.clone(),
                    source: e,
                };
                return Err(Config::locate(e, &file, None));
            }
        };
        Config::parse(&text, &file).map_err(|e| Config::locate(e, &file, Some(&text)))
    }

    /// Locates `e`, an error of the config file `file` (`text`: its contents when known), for
    /// people: the message names the file, the line is found when it can be.
    pub fn locate(e: ConfigError, file: &str, text: Option<&str>) -> ConfigFailure {
        let (message, line) = match &e {
            ConfigError::Parse { line, .. } => (e.to_string(), *line),
            ConfigError::Invalid(msg) => (
                format!("invalid config {file}: {msg}"),
                text.and_then(|t| validation_line(t, msg)),
            ),
            ConfigError::Read { .. } => (e.to_string(), None),
        };
        ConfigFailure {
            message: message.trim_end().to_owned(),
            file: file.to_owned(),
            line,
        }
    }

    /// Loads `path`; a missing file yields defaults.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(t) => Config::parse(&t, &path.display().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(ConfigError::Read {
                path: path.display().to_string(),
                source: e,
            }),
        }
    }

    /// Default config file path (honours `$M80D_CONFIG`).
    pub fn default_path() -> PathBuf {
        if let Some(p) = std::env::var_os(ENV_CONFIG).filter(|p| !p.is_empty()) {
            return PathBuf::from(p);
        }
        m80_ipc::paths::config_dir().join("config.toml")
    }

    /// A feature's section (`[<name>]`), deserialised; `T::default()` when absent.
    pub fn section<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T, ConfigError> {
        match self.features.get(name) {
            None => Ok(T::default()),
            Some(v) => v
                .clone()
                .try_into()
                .map_err(|e| ConfigError::Invalid(format!("[{name}]: {e}"))),
        }
    }

    /// Checks feature-owned sections: each must belong to a registered feature and pass its
    /// validator.
    fn validate_feature_sections(&self) -> Result<(), ConfigError> {
        let sections = crate::features::config_sections();
        for (name, value) in &self.features {
            match sections.iter().find(|s| s.name == name) {
                Some(s) => (s.validate)(value)
                    .map_err(|e| ConfigError::Invalid(format!("[{name}]: {e}")))?,
                None => {
                    let mut known = vec!["link", "stats", "time", "ipc", "log", "plugins"];
                    known.extend(sections.iter().map(|s| s.name));
                    let known: Vec<String> = known.iter().map(|k| format!("`{k}`")).collect();
                    return Err(ConfigError::Invalid(format!(
                        "unknown field `{name}`, expected one of {}",
                        known.join(", ")
                    )));
                }
            }
        }
        Ok(())
    }

    /// Checks ranges and the endpoint syntax.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.validate_feature_sections()?;
        self.endpoint()?;
        let l = &self.link;
        if !(100..=60_000).contains(&l.request_timeout_ms) {
            return Err(ConfigError::Invalid(
                "link.request_timeout_ms must be 100..=60000".into(),
            ));
        }
        if l.retries > 10 {
            return Err(ConfigError::Invalid("link.retries must be <= 10".into()));
        }
        if l.keepalive_secs > 10 {
            // PROTOCOL.md: the device drops "host linked" after 15 s without a frame; hosts send
            // PING (here: the INFO keepalive) at least every 10 s when otherwise idle.
            return Err(ConfigError::Invalid(
                "link.keepalive_secs must be <= 10 (0 disables)".into(),
            ));
        }
        if !l.host_id.is_empty() && parse_host_id(&l.host_id).is_none() {
            return Err(ConfigError::Invalid(
                "link.host_id must be 32 hex digits (16 bytes)".into(),
            ));
        }
        if l.backoff_max_secs == 0 {
            return Err(ConfigError::Invalid(
                "link.backoff_max_secs must be > 0".into(),
            ));
        }
        let s = &self.stats;
        if s.min_interval_ms < 50 {
            return Err(ConfigError::Invalid(
                "stats.min_interval_ms must be >= 50".into(),
            ));
        }
        if s.default_interval_ms < s.min_interval_ms {
            return Err(ConfigError::Invalid(
                "stats.default_interval_ms must be >= stats.min_interval_ms".into(),
            ));
        }
        if self.time.sync_interval_secs < 60 {
            return Err(ConfigError::Invalid(
                "time.sync_interval_secs must be >= 60".into(),
            ));
        }
        if self
            .log
            .level
            .parse::<tracing_subscriber::filter::Targets>()
            .is_err()
        {
            return Err(ConfigError::Invalid(format!(
                "log.level {:?} is not a valid filter",
                self.log.level
            )));
        }
        Ok(())
    }

    /// Parsed endpoint.
    pub fn endpoint(&self) -> Result<Endpoint, ConfigError> {
        self.link
            .endpoint
            .parse()
            .map_err(|e: m80_link::transport::EndpointParseError| {
                ConfigError::Invalid(e.to_string())
            })
    }

    /// USB VID/PID for `auto`.
    pub fn usb_id(&self) -> UsbId {
        UsbId {
            vid: self.link.usb_vid,
            pid: self.link.usb_pid,
        }
    }

    /// What `auto` discovery matches: VID/PID and the product string (unless empty).
    pub fn usb_filter(&self) -> UsbFilter {
        let p = self.link.usb_product.trim();
        UsbFilter {
            id: self.usb_id(),
            product: (!p.is_empty()).then(|| p.to_owned()),
        }
    }

    /// The configured host id, if set and valid.
    pub fn host_id(&self) -> Option<[u8; 16]> {
        parse_host_id(&self.link.host_id)
    }

    /// The name announced in HELLO: `link.host_name`, else the OS host name.
    pub fn host_name(&self) -> Option<String> {
        if !self.link.host_name.is_empty() {
            return Some(self.link.host_name.clone());
        }
        sysinfo::System::host_name().filter(|n| !n.is_empty())
    }

    /// Makes sure `link.host_id` is set: if it is empty, generates a random 16-byte id and saves
    /// it into the config file at `path` (created if missing; other content, comments included,
    /// is preserved). Returns the new id if one was generated. On error the config is unchanged
    /// and no host id is sent (a host id that changes on every start would be worse than none).
    pub fn ensure_host_id(&mut self, path: &Path) -> Result<Option<String>, ConfigError> {
        if !self.link.host_id.is_empty() {
            return Ok(None);
        }
        let mut id = [0u8; 16];
        getrandom::fill(&mut id)
            .map_err(|e| ConfigError::Invalid(format!("no randomness for link.host_id: {e}")))?;
        let hex = m80_proto::to_hex(&id);
        let io = |e: std::io::Error| ConfigError::Read {
            path: path.display().to_string(),
            source: e,
        };
        let _g = write_lock();
        let old = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(io(e)),
        };
        let new = with_host_id(&old, &hex);
        // Never write something that does not round-trip to the same file content + the new id.
        // (Compare file to file: `self` may carry command-line overrides.)
        let origin = path.display().to_string();
        let mut expect = Config::parse(&old, &origin)?;
        expect.link.host_id = hex.clone();
        if Config::parse(&new, &origin)? != expect {
            return Err(ConfigError::Invalid(format!(
                "cannot add link.host_id to {} automatically; set it by hand",
                path.display()
            )));
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        replace_atomically(path, new.as_bytes()).map_err(io)?;
        self.link.host_id = hex.clone();
        Ok(Some(hex))
    }

    /// Link-layer configuration derived from this config.
    pub fn link_config(&self) -> m80_link::LinkConfig {
        let mut c = m80_link::LinkConfig::default();
        c.hello.host_id = self.host_id();
        c.hello.host_name = self.host_name();
        c.session.request_timeout = Duration::from_millis(self.link.request_timeout_ms);
        c.session.retries = self.link.retries;
        c.keepalive =
            (self.link.keepalive_secs > 0).then(|| Duration::from_secs(self.link.keepalive_secs));
        c.backoff_max = Duration::from_secs(self.link.backoff_max_secs);
        c
    }

    /// IPC endpoint path (config override → `$M80D_SOCKET` → platform default).
    pub fn ipc_path(&self) -> String {
        m80_ipc::paths::endpoint(Some(self.ipc.path.as_str()))
    }

    /// Local plugin store.
    pub fn plugin_store(&self) -> PathBuf {
        if self.plugins.store_dir.is_empty() {
            m80_ipc::paths::data_dir().join("plugins")
        } else {
            PathBuf::from(&self.plugins.store_dir)
        }
    }
}

/// Parses a 32-hex-digit host id.
fn parse_host_id(s: &str) -> Option<[u8; 16]> {
    m80_proto::from_hex(s).and_then(|b| <[u8; 16]>::try_from(b.as_slice()).ok())
}

/// For a TOML line: `Some(true)` if it opens the `[link]` table, `Some(false)` for any other
/// table header, `None` for other lines.
fn header_is_link(line: &str) -> Option<bool> {
    let t = line.trim();
    if t.starts_with("[[") {
        return Some(false);
    }
    let name = t.strip_prefix('[')?.split(']').next().unwrap_or("").trim();
    Some(name == "link")
}

/// True for a `host_id = ...` key line.
fn is_host_id_line(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("host_id")
        .is_some_and(|r| r.trim_start().starts_with('='))
}

/// Config text with `link.host_id` set: replaces an existing `host_id` line in `[link]`, else
/// inserts one right after the `[link]` header, else appends a `[link]` table.
fn with_host_id(text: &str, hex: &str) -> String {
    let line = format!(
        "host_id = \"{hex}\"   # generated by m80d: identifies this computer to the device"
    );
    // Does [link] already have a host_id line (to be replaced in place)?
    let mut in_link = false;
    let has_line = text.lines().any(|l| match header_is_link(l) {
        Some(link) => {
            in_link = link;
            false
        }
        None => in_link && is_host_id_line(l),
    });
    let mut out: Vec<String> = Vec::new();
    let mut in_link = false;
    let mut done = false;
    for l in text.lines() {
        if let Some(link) = header_is_link(l) {
            in_link = link;
            out.push(l.to_owned());
            if in_link && !done && !has_line {
                out.push(line.clone());
                done = true;
            }
        } else if in_link && !done && is_host_id_line(l) {
            out.push(line.clone());
            done = true;
        } else {
            out.push(l.to_owned());
        }
    }
    let mut s = out.join("\n");
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    if !done {
        if !s.is_empty() {
            s.push('\n');
        }
        s.push_str("[link]\n");
        s.push_str(&line);
        s.push('\n');
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Changing config.toml while the service runs

/// Serialises every change this process makes to a config file ([`edit_section`],
/// [`Config::ensure_host_id`]).
static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// For a TOML line: `Some(true)` if it is the header of `[name]` or of one of its subtables
/// (`[name.x]`, `[[name.x]]`), `Some(false)` for any other table header, `None` otherwise.
fn header_of(line: &str, name: &str) -> Option<bool> {
    let t = line.trim_start();
    if !t.starts_with('[') {
        return None;
    }
    let h = t
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or("")
        .trim();
    Some(h == name || h.starts_with(&format!("{name}.")) || h.starts_with(&format!("{name} .")))
}

/// `text` with every `[name]` table (and its subtables) removed and, if `rendered` is given, the
/// rendered section appended at the end.
fn replace_section_text(text: &str, name: &str, rendered: Option<&str>) -> String {
    let mut out: Vec<&str> = vec![];
    let mut inside = false;
    for l in text.lines() {
        if let Some(h) = header_of(l, name) {
            inside = h;
        }
        if !inside {
            out.push(l);
        }
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    let mut s = out.join("\n");
    if let Some(r) = rendered {
        if !s.is_empty() {
            s.push_str("\n\n");
        }
        s.push_str(r);
    }
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// Writes `data` to a temporary file in `path`'s directory and renames it over `path` (atomic on
/// one file system); on failure `path` is unchanged and no temporary file is left.
fn replace_atomically(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map_or_else(|| "config".into(), |n| n.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{name}.{}.m80d-tmp", std::process::id()));
    let r = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// The one way the running service changes `config.toml`: a feature's own section (`[power]`,
/// `[theme]`, `[profile]`, ...). Under one process-wide lock it reads the file as it is now,
/// passes the section's current value (None: absent) to `edit`, which returns the new one (None:
/// remove the section), puts the rendered section in place of the old one (the rest of the file,
/// comments included, stays as it is) and replaces the file atomically. Features that write
/// their own sections at the same time therefore never lose each other's change: each write
/// starts from the file the previous one left.
///
/// Refuses, leaving the file unchanged, unless the result parses (and validates) back to the
/// configuration the file held with only `[name]` changed. The file and its directory are
/// created if missing. Returns the section's previous value, which
/// `edit_section(path, name, |_| Ok(previous))` puts back (again without touching other sections).
pub fn edit_section<T: Serialize>(
    path: &Path,
    name: &str,
    edit: impl FnOnce(Option<&toml::Value>) -> Result<Option<T>, String>,
) -> Result<Option<toml::Value>, String> {
    let _g = write_lock();
    let io = |e: std::io::Error| format!("{}: {e}", path.display());
    let old = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(io(e)),
    };
    let origin = path.display().to_string();
    let mut expect = Config::parse(&old, &origin).map_err(|e| e.to_string())?;
    let previous = expect.features.get(name).cloned();
    let section = edit(previous.as_ref())?;
    let rendered = match &section {
        Some(s) => {
            let value = toml::Value::try_from(s).map_err(|e| e.to_string())?;
            expect.features.insert(name.to_owned(), value);
            Some(toml::to_string(&BTreeMap::from([(name, s)])).map_err(|e| e.to_string())?)
        }
        None => {
            expect.features.remove(name);
            None
        }
    };
    let new = replace_section_text(&old, name, rendered.as_deref());
    let got = Config::parse(&new, &origin).map_err(|e| e.to_string())?;
    if got != expect {
        return Err(format!(
            "cannot update [{name}] in {} automatically; edit it by hand",
            path.display()
        ));
    }
    if new != old || !path.exists() {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        replace_atomically(path, new.as_bytes()).map_err(io)?;
    }
    Ok(previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exit record's and `m80d diagnose`'s location of a mistake (lifecycle README "The exit
    /// record": the TOML error's span, or the line of a known key a validation error names).
    #[test]
    fn failures_are_located() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        // the contract's fixture case: a value missing on line 3
        std::fs::write(&p, "# mine\n[log]\nlevel = \n").unwrap();
        let f = Config::load_located(&p).unwrap_err();
        assert_eq!(f.line, Some(3), "{f:?}");
        assert_eq!(f.file, p.display().to_string());
        assert!(
            f.message.starts_with(&format!(
                "invalid config {}: TOML parse error at line 3",
                p.display()
            )),
            "{}",
            f.message
        );
        assert!(!f.message.ends_with('\n'));
        // an unknown key: the parser's span
        std::fs::write(&p, "[link]\n\nendpont = \"typo\"\n").unwrap();
        assert_eq!(Config::load_located(&p).unwrap_err().line, Some(3));
        // a validation error of a known key: its line inside its section
        std::fs::write(
            &p,
            "[stats]\nmin_interval_ms = 100\n[link]\nretries = 2\nrequest_timeout_ms   = 5\n",
        )
        .unwrap();
        let f = Config::load_located(&p).unwrap_err();
        assert_eq!(f.line, Some(5), "{f:?}");
        assert!(
            f.message.contains("link.request_timeout_ms must be"),
            "{}",
            f.message
        );
        assert!(
            f.message.contains(&p.display().to_string()),
            "names the file"
        );
        // an unknown section: its header
        std::fs::write(&p, "[link]\nretries = 2\n\n[nosuchfeature]\nx = 1\n").unwrap();
        assert_eq!(Config::load_located(&p).unwrap_err().line, Some(4));
        // a message that names no key: no line
        assert_eq!(validation_line("[link]\n", "something else"), None);
        // a missing file is the defaults; an unreadable one has no line
        assert_eq!(
            Config::load_located(&t.path().join("none.toml")).unwrap(),
            Config::default()
        );
        let f = Config::load_located(t.path()).unwrap_err();
        assert!(f.message.starts_with("cannot read"), "{}", f.message);
        assert_eq!(f.line, None);
    }

    #[test]
    fn empty_file_is_defaults() {
        let c = Config::parse("", "t").unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(c.endpoint().unwrap(), Endpoint::Auto);
        assert_eq!(c.usb_id(), UsbId::default());
        assert_eq!(c.usb_filter(), UsbFilter::default());
        assert_eq!(c.link_config().keepalive, Some(Duration::from_secs(10)));
    }

    #[test]
    fn full_file_parses_including_hex() {
        let c = Config::parse(
            r#"
            [link]
            endpoint = "tcp://127.0.0.1:7880"
            usb_vid = 0x1234
            usb_pid = 0xABCD
            usb_product = "Other Screen"
            keepalive_secs = 0
            retries = 5
            [stats]
            default_interval_ms = 500
            min_interval_ms = 100
            temperatures = false
            [time]
            sync_interval_secs = 600
            [ipc]
            path = "/tmp/x.sock"
            [log]
            level = "debug,m80_link=trace"
            [plugins]
            store_dir = "/tmp/plugins"
            "#,
            "t",
        )
        .unwrap();
        assert_eq!(
            c.endpoint().unwrap(),
            Endpoint::Tcp("127.0.0.1:7880".into())
        );
        assert_eq!(
            c.usb_id(),
            UsbId {
                vid: 0x1234,
                pid: 0xABCD
            }
        );
        assert_eq!(c.usb_filter().product.as_deref(), Some("Other Screen"));
        assert_eq!(c.link_config().keepalive, None);
        assert_eq!(c.link_config().session.retries, 5);
        let loose = Config::parse("[link]\nusb_product = \"\"", "t").unwrap();
        assert_eq!(loose.usb_filter().product, None);
        assert_eq!(c.ipc_path(), "/tmp/x.sock");
        assert_eq!(c.plugin_store(), PathBuf::from("/tmp/plugins"));
        assert!(!c.stats.temperatures);
    }

    #[test]
    fn rejects_unknown_keys_bad_values_and_syntax() {
        for (text, needle) in [
            ("[link]\nendpont = \"auto\"", "unknown field"),
            ("[linky]\n", "unknown field"),
            ("[link]\nendpoint = \"bogus\"", "invalid endpoint"),
            ("[link]\nrequest_timeout_ms = 5", "request_timeout_ms"),
            ("[stats]\nmin_interval_ms = 10", "min_interval_ms"),
            (
                "[stats]\ndefault_interval_ms = 100\nmin_interval_ms = 200",
                "default_interval_ms",
            ),
            ("[time]\nsync_interval_secs = 1", "sync_interval_secs"),
            ("[link]\nkeepalive_secs = 11", "keepalive_secs"),
            ("[link]\nhost_id = \"abc\"", "host_id"),
            ("[link]\nusb_vid = 70000", "usb_vid"),
            ("not toml [", "invalid config"),
        ] {
            let e = Config::parse(text, "t").unwrap_err().to_string();
            assert!(e.contains(needle), "{text:?}: {e}");
        }
    }

    #[test]
    fn feature_sections_are_typed_and_default_when_absent() {
        #[derive(Debug, Default, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Demo {
            level: u32,
        }
        let mut c = Config::default();
        assert_eq!(c.section::<Demo>("demo").unwrap(), Demo::default());
        c.features
            .insert("demo".into(), toml::from_str("level = 7").unwrap());
        assert_eq!(c.section::<Demo>("demo").unwrap(), Demo { level: 7 });
        c.features
            .insert("demo".into(), toml::from_str("lvl = 7").unwrap());
        assert!(c.section::<Demo>("demo").is_err());
        // no registered feature owns [demo]
        let e = c.validate().unwrap_err().to_string();
        assert!(e.contains("unknown field `demo`"), "{e}");
    }

    #[test]
    fn host_id_is_generated_once_and_persisted() {
        let t = tempfile::tempdir().unwrap();
        // Missing file (and directory): created with just the id.
        let p = t.path().join("sub/config.toml");
        let mut c = Config::default();
        let id = c.ensure_host_id(&p).unwrap().unwrap();
        assert_eq!(id.len(), 32);
        assert_eq!(c.link.host_id, id);
        let reloaded = Config::load(&p).unwrap();
        assert_eq!(reloaded.link.host_id, id);
        assert_eq!(
            reloaded.host_id().map(|b| m80_proto::to_hex(&b)),
            Some(id.clone())
        );
        // Stable: nothing to do the next time.
        let mut again = reloaded.clone();
        assert_eq!(again.ensure_host_id(&p).unwrap(), None);
        assert_eq!(again.link_config().hello.host_id, reloaded.host_id());

        // Existing file with comments and a [link] table: preserved, id inserted into [link].
        let p = t.path().join("c2.toml");
        let text = "# my settings\n[link]\nendpoint = \"tcp://127.0.0.1:1\" # emulator\n\n[time]\nsync_interval_secs = 600\n";
        std::fs::write(&p, text).unwrap();
        let mut c = Config::load(&p).unwrap();
        let id = c.ensure_host_id(&p).unwrap().unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(
            written.starts_with("# my settings\n[link]\nhost_id = "),
            "{written}"
        );
        assert!(written.contains("# emulator") && written.contains("sync_interval_secs = 600"));
        let c2 = Config::load(&p).unwrap();
        assert_eq!(
            (c2.link.host_id.as_str(), c2.time.sync_interval_secs),
            (id.as_str(), 600)
        );
        assert_eq!(c2.link.endpoint, "tcp://127.0.0.1:1");

        // No [link] table: one is appended. An explicit empty host_id is replaced.
        for text in [
            "[time]\nsync_interval_secs = 120",
            "[link]\nhost_id = \"\"\nretries = 3\n",
        ] {
            let p = t.path().join("c3.toml");
            std::fs::write(&p, text).unwrap();
            let mut c = Config::load(&p).unwrap();
            let id = c.ensure_host_id(&p).unwrap().unwrap();
            assert_eq!(Config::load(&p).unwrap().link.host_id, id, "{text:?}");
        }
        // Command-line overrides (endpoint, socket) do not get in the way and are not written.
        let p = t.path().join("c4.toml");
        std::fs::write(&p, "[link]\nendpoint = \"tcp://127.0.0.1:2\"\n").unwrap();
        let mut c = Config::load(&p).unwrap();
        c.link.endpoint = "tcp://127.0.0.1:3".into();
        c.ipc.path = "/tmp/elsewhere.sock".into();
        let id = c.ensure_host_id(&p).unwrap().unwrap();
        let back = Config::load(&p).unwrap();
        assert_eq!(
            (back.link.host_id, back.link.endpoint.as_str()),
            (id, "tcp://127.0.0.1:2")
        );
        assert_eq!(c.link.endpoint, "tcp://127.0.0.1:3");
        // Two installs get different ids.
        let (mut a, mut b) = (Config::default(), Config::default());
        let a = a.ensure_host_id(&t.path().join("a.toml")).unwrap();
        let b = b.ensure_host_id(&t.path().join("b.toml")).unwrap();
        assert_ne!(a, b);
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_config_leaves_host_id_unset() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("ro");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let mut c = Config::default();
        let r = c.ensure_host_id(&dir.join("config.toml"));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(r.is_err());
        assert!(c.link.host_id.is_empty());
        assert_eq!(c.link_config().hello.host_id, None);
    }

    #[test]
    fn host_name_defaults_to_the_os_name() {
        let mut c = Config::default();
        assert!(c.host_name().is_some_and(|n| !n.is_empty()));
        c.link.host_name = "desk".into();
        assert_eq!(c.link_config().hello.host_name.as_deref(), Some("desk"));
    }

    /// The features' config writers (power, theme, profile rename) running at the same time on
    /// one file: every one of them ends with its own last value, none is lost (wave-2
    /// integration: each used to read, rewrite and replace the whole file under its own lock).
    #[test]
    fn concurrent_section_writes_lose_nothing() {
        use crate::features::power::store::{self as power, PowerSection};
        use crate::features::profile::store as profile;
        use crate::features::theme::store::{self as theme, ThemeSection};
        use m80_ipc::api::power::PartialPolicy;

        const N: u32 = 60;
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        std::fs::write(&p, "# mine\n[link]\nhost_name = \"desk\" # keep me\n").unwrap();
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 1..=N {
                    let sec = PowerSection {
                        global: Some(PartialPolicy {
                            dim_after_s: Some(100 + i),
                            ..PartialPolicy::default()
                        }),
                        ..PowerSection::default()
                    };
                    power::write_section(&p, &sec).unwrap();
                }
            });
            s.spawn(|| {
                for i in 1..=N {
                    let sec = ThemeSection {
                        global: Some(format!("t{i}")),
                        ..ThemeSection::default()
                    };
                    theme::write_section(&p, &sec).unwrap();
                }
            });
            s.spawn(|| {
                for i in 1..=N {
                    profile::write_name(&p, &format!("Mac {i}")).unwrap();
                }
            });
        });
        let c = Config::load(&p).unwrap();
        let pw: PowerSection = c.section("power").unwrap();
        let th: ThemeSection = c.section("theme").unwrap();
        let pr: profile::ProfileSection = c.section("profile").unwrap();
        assert_eq!(pw.global.and_then(|g| g.dim_after_s), Some(100 + N));
        assert_eq!(th.global.as_deref(), Some(format!("t{N}").as_str()));
        assert_eq!(pr.name.as_deref(), Some(format!("Mac {N}").as_str()));
        assert_eq!(c.link.host_name, "desk");
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            text.starts_with("# mine\n[link]\nhost_name = \"desk\" # keep me\n"),
            "{text}"
        );
        let left: Vec<_> = std::fs::read_dir(t.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["config.toml"], "no temporary file left");
    }

    #[test]
    fn edit_section_refuses_what_it_cannot_rewrite_and_restores_one_section() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        // an inline table: refused, the file unchanged
        std::fs::write(&p, "profile = { name = \"Y\" }\n").unwrap();
        let r = edit_section(&p, "profile", |_| {
            Ok(Some(toml::Value::Table(Default::default())))
        });
        assert!(r.is_err(), "{r:?}");
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "profile = { name = \"Y\" }\n"
        );
        // an invalid value: refused by the section's validator, the file unchanged
        std::fs::write(&p, "[time]\nsync_interval_secs = 600\n").unwrap();
        let bad: toml::Value = toml::from_str("name = \"\"\n").unwrap();
        assert!(edit_section(&p, "profile", |_| Ok(Some(bad))).is_err());
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "[time]\nsync_interval_secs = 600\n"
        );
        // the previous value comes back, and putting it back changes only that section
        let v: toml::Value = toml::from_str("name = \"A\"\n").unwrap();
        assert_eq!(
            edit_section(&p, "profile", |_| Ok(Some(v.clone()))).unwrap(),
            None
        );
        let w: toml::Value = toml::from_str("name = \"B\"\n").unwrap();
        let prev = edit_section(&p, "profile", |cur| {
            assert_eq!(cur, Some(&v));
            Ok(Some(w))
        })
        .unwrap();
        assert_eq!(prev, Some(v.clone()));
        edit_section(&p, "profile", |_| Ok(prev)).unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.features.get("profile"), Some(&v));
        assert_eq!(c.time.sync_interval_secs, 600);
        // None removes the section
        edit_section::<toml::Value>(&p, "profile", |_| Ok(None)).unwrap();
        assert!(!Config::load(&p).unwrap().features.contains_key("profile"));
    }

    #[test]
    fn missing_file_is_defaults() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(
            Config::load(&t.path().join("nope.toml")).unwrap(),
            Config::default()
        );
        let p = t.path().join("c.toml");
        std::fs::write(&p, "[time]\nsync_interval_secs = 120\n").unwrap();
        assert_eq!(Config::load(&p).unwrap().time.sync_interval_secs, 120);
    }
}
