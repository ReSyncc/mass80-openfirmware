//! Shared harness: the m80d service core running in-process against m80-sim.
//!
//! Isolation: a test service never reads or writes the owner's real files. Every test starts its
//! service through [`service`], which gives it private locations ([`Private`]) for whatever the
//! test did not set itself (the plugin store, the theme store, the wallpaper store, the fw feature's
//! directory, the activity history;
//! [`start_with`] also puts the config file there, and with it the profile feature's sync state)
//! and then checks every location the running service resolved ([`service_paths`]): none may be
//! in the real configuration or data directories or anywhere under `$HOME` outside the temp
//! directory ([`violations`]). `tests/isolation.rs` checks that no test starts a service any other way.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use m80_link::{Connector, LinkState};
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::activity::{ActivityDataDir, ActivityFeature};
use m80d::features::deck::{DeckFeature, DeckFilesDir};
use m80d::features::fw::{FwEnv, FwFeature};
use m80d::features::imaging::{ImagingFeature, ImagingStoreDir};
use m80d::features::media::{MediaDataDir, MediaFeature};
use m80d::features::profile::ProfileFeature;
use m80d::features::theme::{ThemeFeature, ThemeStoreDir};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, Service, ServiceHandle, ServiceOptions, StaticLister};
use tempfile::TempDir;

/// A running service + simulator pair.
pub struct Harness {
    pub sim: Sim,
    pub service: Option<Service>,
    pub h: ServiceHandle,
    pub sd: TempDir,
    pub store: TempDir,
    /// The service's private configuration and data directories.
    pub private: Private,
}

/// Private locations for one test service: `<root>/config` (the config file, and next to it the
/// profile feature's sync state; created only when something is written there, so a service
/// without one keeps that state in memory as before) and `<root>/data` (stores).
#[derive(Debug)]
pub struct Private {
    root: TempDir,
}

impl Default for Private {
    fn default() -> Self {
        Private::new()
    }
}

impl Private {
    pub fn new() -> Private {
        Private {
            root: tempfile::tempdir().unwrap(),
        }
    }

    pub fn root(&self) -> &Path {
        self.root.path()
    }

    /// `<root>/config/config.toml` (not created).
    pub fn config_path(&self) -> PathBuf {
        self.root.path().join("config").join("config.toml")
    }

    /// `<root>/data`.
    pub fn data_dir(&self) -> PathBuf {
        self.root.path().join("data")
    }
}

/// Starts a test service: the only way tests start one. Locations the options leave at their
/// defaults (which are in the owner's real data directory) are moved into `private`: the plugin
/// store (`plugins.store_dir` empty), the theme store (no [`ThemeStoreDir`]), the wallpaper store (no
/// [`ImagingStoreDir`]: `<private data>/wallpapers`), the deck feature's
/// files without a config directory (no [`DeckFilesDir`]: `<private data>/deck`), the fw
/// feature's directory (no [`FwEnv`]: an inert one in `<private data>/fw`) and the activity history
/// (no [`ActivityDataDir`]: `<private data>/activity.json`). Then every
/// location the started service resolved is checked; a test service that would touch the real
/// home directory panics here, before the test runs.
pub fn service(mut opts: ServiceOptions, private: &Private) -> Service {
    // No wallpaper unless the test configures `[imaging]` (an empty `[imaging]` table gives the real
    // defaults: never-written slots showing the theme's starter, imaging decision I6). The tests of the
    // other features were written for a theme section without `wp` keys; a test service of theirs keeps
    // that section.
    if !opts.config.features.contains_key("imaging") {
        let none = Config::parse("[imaging.global]\nwallpapers = []\n", "test harness").unwrap();
        opts.config.features.extend(none.features);
    }
    // No real now-playing source unless the test configures `[media]` (tests never read what plays
    // on this computer; the media tests inject their own source or configure the fake one).
    if !opts.config.features.contains_key("media") {
        let none = Config::parse("[media]\nsource = \"none\"\n", "test harness").unwrap();
        opts.config.features.extend(none.features);
    }
    if !opts.extensions.contains::<MediaDataDir>() {
        opts.extensions
            .insert(MediaDataDir(private.data_dir().join("media")));
    }
    if opts.config.plugins.store_dir.is_empty() {
        opts.config.plugins.store_dir = private.data_dir().join("plugins").display().to_string();
    }
    if !opts.extensions.contains::<ThemeStoreDir>() {
        opts.extensions
            .insert(ThemeStoreDir(private.data_dir().join("themes")));
    }
    if !opts.extensions.contains::<ImagingStoreDir>() {
        opts.extensions
            .insert(ImagingStoreDir(private.data_dir().join("wallpapers")));
    }
    if !opts.extensions.contains::<DeckFilesDir>() {
        opts.extensions
            .insert(DeckFilesDir(private.data_dir().join("deck")));
    }
    if !opts.extensions.contains::<FwEnv>() {
        opts.extensions
            .insert(FwEnv::inert(private.data_dir().join("fw")));
    }
    if !opts.extensions.contains::<ActivityDataDir>() {
        opts.extensions.insert(ActivityDataDir(private.data_dir()));
    }
    let service = Service::start(opts);
    let paths = service_paths(&service.handle());
    let bad = violations(&paths);
    assert!(
        bad.is_empty(),
        "a test service would touch the owner's real files: {bad:#?} (all: {paths:#?})"
    );
    service
}

/// Every location a running service reads or writes on its own (not paths a test names in an IPC
/// call), labelled. Every registered feature must be classified here: a new feature with files
/// of its own adds them, so the isolation guard covers it.
pub fn service_paths(h: &ServiceHandle) -> Vec<(String, PathBuf)> {
    let st = h.status().service;
    let config = PathBuf::from(&st.config_path);
    let mut v = vec![("config file".to_string(), config.clone())];
    if Path::new(&st.ipc_path).is_absolute() {
        v.push(("IPC endpoint".into(), PathBuf::from(&st.ipc_path)));
    }
    for f in h.features() {
        match f.name() {
            // no files of their own (files: only the local paths named in its IPC calls;
            // power: the config file; the wave-3 scaffolds: none yet, each lane classifies what
            // its feature adds)
            "stats" | "time" | "devices" | "settings" | "files" | "log" | "settings_device"
            | "power" | "home" | "sound" | "lifecycle" => {}
            // <data dir>/media/: the macOS read helper (np_helper.dylib)
            "media" => v.push((
                "media helper directory".into(),
                h.feature::<MediaFeature>().unwrap().data_dir().to_path_buf(),
            )),
            // <data dir>/activity.json
            "activity" => v.extend(
                h.feature::<ActivityFeature>()
                    .and_then(ActivityFeature::file_path)
                    .map(|p| ("activity history".to_string(), p.to_path_buf())),
            ),
            // <config dir>/deck/ (configuration, state, log, images, rendered icons), or a
            // temporary directory without a config directory
            "deck" => v.push((
                "Quick Actions store".into(),
                h.feature::<DeckFeature>()
                    .and_then(DeckFeature::store_dir)
                    .unwrap_or_else(|| config.parent().unwrap_or(Path::new("")).join("deck")),
            )),
            "plugins" => v.push(("plugin store".into(), h.config().plugin_store())),
            "profile" => {
                let dir = h
                    .feature::<ProfileFeature>()
                    .and_then(ProfileFeature::store_dir)
                    .unwrap_or_else(|| config.parent().unwrap_or(Path::new("")).join("profile"));
                v.push(("profile sync state".into(), dir));
            }
            // <data dir>/wallpapers/: starter and picture device files, library.json
            "imaging" => v.push((
                "wallpaper store".into(),
                h.feature::<ImagingFeature>().unwrap().store_dir().to_path_buf(),
            )),
            "theme" => v.push((
                "theme store".into(),
                h.feature::<ThemeFeature>().unwrap().store_dir().to_path_buf(),
            )),
            // <data dir>/fw/: the journal, the keyboard records, the image store
            "fw" => v.push((
                "firmware update directory".into(),
                h.feature::<FwFeature>().unwrap().data_dir().to_path_buf(),
            )),
            other => panic!(
                "feature {other:?} is not classified in tests/common `service_paths`: add the files \
                 it reads or writes on its own (or list it with the features that have none)"
            ),
        }
    }
    v
}

/// The entries of `paths` in the owner's real places: the service's real configuration or data
/// directory, or anywhere under `$HOME` outside the temp directory (a relative path counts from
/// the current directory, the repository).
pub fn violations(paths: &[(String, PathBuf)]) -> Vec<String> {
    let real = [m80_ipc::paths::data_dir(), m80_ipc::paths::config_dir()];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let tmp = std::env::temp_dir();
    let cwd = std::env::current_dir().unwrap();
    paths
        .iter()
        .filter_map(|(what, p)| {
            let p = if p.is_absolute() {
                p.clone()
            } else {
                cwd.join(p)
            };
            let under_home = home
                .as_ref()
                .is_some_and(|h| p.starts_with(h) && !p.starts_with(&tmp));
            (real.iter().any(|r| p.starts_with(r)) || under_home)
                .then(|| format!("{what}: {}", p.display()))
        })
        .collect()
}

pub fn base_config(store: &Path) -> Config {
    let mut c = Config::default();
    c.plugins.store_dir = store.display().to_string();
    c
}

/// Starts sim + service. `sim_cfg` / `cfg` customise the defaults.
pub fn start(sim_cfg: impl FnOnce(&mut SimConfig), cfg: impl FnOnce(&mut Config)) -> Harness {
    start_ext(sim_cfg, cfg, Extensions::default())
}

/// [`start`] with extensions for the features (e.g. `m80d::WithoutFeatures`).
pub fn start_ext(
    sim_cfg: impl FnOnce(&mut SimConfig),
    cfg: impl FnOnce(&mut Config),
    extensions: Extensions,
) -> Harness {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let mut sc = SimConfig::new(sd.path());
    sim_cfg(&mut sc);
    let sim = Sim::new(sc).unwrap();
    let mut c = base_config(store.path());
    cfg(&mut c);
    let connector: Arc<dyn Connector> = sim.connector();
    start_with_ext(sim, connector, c, sd, store, extensions)
}

pub fn start_with(
    sim: Sim,
    connector: Arc<dyn Connector>,
    config: Config,
    sd: TempDir,
    store: TempDir,
) -> Harness {
    start_with_ext(sim, connector, config, sd, store, Extensions::default())
}

pub fn start_with_ext(
    sim: Sim,
    connector: Arc<dyn Connector>,
    config: Config,
    sd: TempDir,
    store: TempDir,
    extensions: Extensions,
) -> Harness {
    let private = Private::new();
    let service = service(
        ServiceOptions {
            config,
            config_path: private.config_path(),
            connector,
            stats: Box::new(SyntheticSource::default()),
            // fake descriptors (no port is opened): m80fw, and a look-alike with the same generic VID/PID
            devices: Arc::new(StaticLister(vec![
                m80_link::PortInfo::usb(
                    "/dev/cu.usbmodem-fake".into(),
                    0x303A,
                    0x4001,
                    Some("M80-0000000000A1".into()),
                    Some("m80 open firmware".into()),
                    Some(m80_link::transport::M80FW_USB_PRODUCT.into()),
                    &m80_link::UsbFilter::default(),
                ),
                m80_link::PortInfo::usb(
                    "/dev/cu.usbmodem-other".into(),
                    0x303A,
                    0x4001,
                    Some("1234".into()),
                    Some("Espressif".into()),
                    Some("TinyUSB CDC".into()),
                    &m80_link::UsbFilter::default(),
                ),
            ])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions,
        },
        &private,
    );
    let h = service.handle();
    Harness {
        sim,
        service: Some(service),
        h,
        sd,
        store,
        private,
    }
}

impl Harness {
    /// Waits until the link generation reaches `generation`.
    pub async fn linked(&self, generation: u64) -> Arc<m80_link::LinkInfo> {
        let mut rx = self.h.watch_link();
        let st = tokio::time::timeout(
            Duration::from_secs(120),
            rx.wait_for(|s| matches!(s, LinkState::Linked(i) if i.generation >= generation)),
        )
        .await
        .expect("timed out waiting for link")
        .unwrap()
        .clone();
        st.linked().unwrap().clone()
    }

    /// Waits for a sim-state predicate (bounded, so a bug fails instead of hanging).
    pub async fn sim_until(&self, what: &str, pred: impl Fn(&m80_sim::SimState) -> bool) {
        tokio::time::timeout(Duration::from_secs(300), self.sim.wait_until(pred))
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for: {what}"));
    }

    pub async fn shutdown(mut self) {
        if let Some(s) = self.service.take() {
            s.shutdown().await;
        }
    }
}

/// Writes a file and returns its path.
pub fn write_file(dir: &Path, rel: &str, data: &[u8]) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
    p
}

/// Deterministic pseudo-random bytes.
pub fn bytes(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// Creates a plugin package directory.
pub fn make_plugin(dir: &Path, id: &str, with_host: bool) -> PathBuf {
    let root = dir.join(format!("pkg-{id}"));
    let host = if with_host {
        r#","host_wasm":"host.wasm""#
    } else {
        ""
    };
    write_file(
        &root,
        "manifest.json",
        format!(
            r#"{{"id":"{id}","name":"Plugin {id}","version":"1.2.3","device_wasm":"device.wasm"{host},"permissions":["stats","time"]}}"#
        )
        .as_bytes(),
    );
    write_file(&root, "device.wasm", b"\0asm\x01\0\0\0device");
    if with_host {
        write_file(&root, "host.wasm", b"\0asm\x01\0\0\0host");
    }
    write_file(&root, "assets/img/icon.png", &bytes(5000, 7));
    write_file(&root, ".DS_Store", b"junk");
    root
}
