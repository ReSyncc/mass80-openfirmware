//! The feature's environment (`docs/contracts/fw-update/README.md` "Seams" FU-S3, owner fw-host): everything the
//! feature touches on the real system, so tests give it fakes and temporary directories.
//!
//! * [`FwEnv::real`] — the real system: `m80_flash::ports::SystemPorts`, `m80_flash::EspflashConnector`, the system
//!   clock, the lock probe and the sleep assertion of `macos.rs` / `windows.rs`, the bundled image's directory. It is
//!   the **only** place that switches the guard crate's real devices on (the guard refuses every listing, open and
//!   connection until then; `m80-flash/tests/real_devices.rs` scans the tree for the call), and only `main.rs` calls it,
//!   for `m80d run` (`host/tests/fw_surfaces.rs` checks both). A test never constructs it: test services get
//!   [`FwEnv::inert`] (`host/tests/common`) or an environment of fakes.
//! * [`FwEnv::inert`] — no ports, no flasher, no bundled image: `fw.start` is refused `unavailable`, nothing is listed.
//!
//! `clock` is the guard's clock (`m80_flash::Session::start`'s 5 s from the reset to the watchdogs off, A5). The job's
//! own waits (the console's 6 s, the catch's polls, the link) run on the service's timers, which tests pause.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use m80_flash::ports::{ConsolePort, PortEntry, PortWorld};
use m80_flash::{Clock, Connector, FlashError, Flasher};

/// host/crates/m80d/src/features/fw/env.rs — everything the feature touches on the real system.
pub struct FwEnv {
    /// `<data dir>/fw/` (journal, keyboards, images).
    pub data_dir: PathBuf,
    /// macOS `<exe>/../Resources/firmware`, Windows `<exe dir>/firmware`, Linux also `<exe dir>/../lib/MASS80
    /// Manager/firmware` (`bundled_dirs`).
    pub bundled_dir: Option<PathBuf>,
    pub ports: Arc<dyn PortWorld>,
    pub connector: Arc<dyn Connector>,
    pub clock: Arc<dyn Clock>,
    pub locked: Arc<dyn Fn() -> bool + Send + Sync>,
    pub sleep: Arc<dyn SleepGuard>,
    /// `m80_flash::VENDOR_BOOT_REGION_SHA256` in `real()`.
    pub boot_region_sha256: [u8; 32],
}

impl std::fmt::Debug for FwEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FwEnv")
            .field("data_dir", &self.data_dir)
            .field("bundled_dir", &self.bundled_dir)
            .field("ports", &self.ports)
            .field("connector", &self.connector)
            .field("clock", &self.clock)
            .field("sleep", &self.sleep)
            .finish_non_exhaustive()
    }
}

pub trait SleepGuard: Send + Sync + std::fmt::Debug {
    /// Holds the computer awake until the returned value is dropped.
    fn hold(&self, why: &str) -> Box<dyn Send>;
}

/// The one empty bus of [`FwEnv::inert`] (by identity: a service whose ports are these cannot update firmware).
fn inert_ports() -> Arc<dyn PortWorld> {
    static PORTS: OnceLock<Arc<dyn PortWorld>> = OnceLock::new();
    PORTS.get_or_init(|| Arc::new(NoPorts)).clone()
}

impl FwEnv {
    /// The real system. Only main.rs calls it (a grep test), inserting it into `ServiceOptions::extensions`. Never
    /// fails: what it cannot set up (no data dir, no bundled image) is logged and left out (`inert` parts).
    pub fn real() -> FwEnv {
        let data_dir = m80_ipc::paths::data_dir().join("fw");
        if let Err(e) = std::fs::create_dir_all(&data_dir) {
            tracing::warn!(dir = %data_dir.display(), error = %e,
                "fw: no data directory; firmware updates are unavailable in this service");
            return FwEnv::inert(data_dir);
        }
        let bundled_dir = bundled_dir();
        match &bundled_dir {
            Some(d) => tracing::info!(dir = %d.display(), "fw: the bundled firmware directory"),
            None => tracing::info!("fw: no bundled firmware directory (a service started outside the app)"),
        }
        // The guard crate refuses every real listing, open and connection until this call; this service is the
        // only process that may touch the keyboard's ports (README O5, P1).
        m80_flash::enable_real_devices();
        FwEnv {
            data_dir,
            bundled_dir,
            ports: Arc::new(m80_flash::ports::SystemPorts),
            connector: Arc::new(m80_flash::EspflashConnector),
            clock: Arc::new(m80_flash::SystemClock),
            locked: Arc::new(computer_locked),
            sleep: Arc::new(SystemSleep),
            boot_region_sha256: m80_flash::VENDOR_BOOT_REGION_SHA256,
        }
    }

    /// No ports, no flasher, no bundled image: `fw.start` is refused `unavailable`. What a service gets without the
    /// extension, so no test can reach a real port by accident.
    pub fn inert(data_dir: PathBuf) -> FwEnv {
        FwEnv {
            data_dir,
            bundled_dir: None,
            ports: inert_ports(),
            connector: Arc::new(NoConnector),
            clock: Arc::new(m80_flash::SystemClock),
            locked: Arc::new(|| false),
            sleep: Arc::new(NoSleep),
            boot_region_sha256: m80_flash::VENDOR_BOOT_REGION_SHA256,
        }
    }

    /// Whether this is [`FwEnv::inert`]'s environment (or one that could not set up its data directory): such a
    /// service answers `fw.status` and refuses `fw.start` `unavailable`.
    pub fn is_inert(&self) -> bool {
        Arc::ptr_eq(&self.ports, &inert_ports())
    }
}

/// The app's `productName` (`host/ui/src-tauri/tauri.conf.json`; its `tests/fw_packaging.rs` checks the two agree).
/// Tauri's Linux packages put the app's resources in `<prefix>/lib/<productName>/` and the sidecars in `<prefix>/bin/`
/// (the .deb's `/usr`, the AppImage's `$APPDIR/usr`).
pub const LINUX_APP_PRODUCT_NAME: &str = "MASS80 Manager";

/// The first directory of [`bundled_dirs`] that exists.
fn bundled_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundled_dirs(&exe, std::env::consts::OS)
        .into_iter()
        .find(|d| d.is_dir())
}

/// Where an app bundle puts its firmware, for a service executable at `exe` on `os` (`std::env::consts::OS`), in the
/// order tried: macOS `<exe>/../Resources/firmware` (the app bundle's `Contents/Resources/firmware`); elsewhere
/// `<exe dir>/firmware` (Windows: `<install dir>\firmware`), and on Linux then
/// `<exe dir>/../lib/<LINUX_APP_PRODUCT_NAME>/firmware` (the app's .deb and AppImage). Public for the app's packaging
/// test (`host/ui/src-tauri/tests/fw_packaging.rs`).
pub fn bundled_dirs(exe: &Path, os: &str) -> Vec<PathBuf> {
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    let up = dir.parent();
    match os {
        "macos" => up.map(|c| c.join("Resources").join("firmware")).into_iter().collect(),
        "linux" => std::iter::once(dir.join("firmware"))
            .chain(up.map(|p| p.join("lib").join(LINUX_APP_PRODUCT_NAME).join("firmware")))
            .collect(),
        _ => vec![dir.join("firmware")],
    }
}

/// README "Who may start an update": the session is locked or not on the console (macOS: the probe the power
/// feature and Deck use; Windows: `windows.rs`, unverified; elsewhere never).
fn computer_locked() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::features::power::idle::macos::session_locked()
    }
    #[cfg(windows)]
    {
        super::windows::session_locked()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

/// The sleep assertion of a running job (README "When the app or the service dies").
#[derive(Debug)]
struct SystemSleep;

impl SleepGuard for SystemSleep {
    fn hold(&self, why: &str) -> Box<dyn Send> {
        #[cfg(target_os = "macos")]
        {
            super::macos::prevent_idle_sleep(why)
        }
        #[cfg(windows)]
        {
            super::windows::prevent_idle_sleep(why)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = why;
            Box::new(())
        }
    }
}

/// An empty bus that opens nothing.
#[derive(Debug)]
struct NoPorts;

impl PortWorld for NoPorts {
    fn list(&self) -> std::io::Result<Vec<PortEntry>> {
        Ok(vec![])
    }
    fn open_console(&self, _entry: &PortEntry) -> std::io::Result<Box<dyn ConsolePort>> {
        Err(std::io::Error::other("unavailable"))
    }
}

/// Connects nothing.
#[derive(Debug)]
struct NoConnector;

impl Connector for NoConnector {
    fn connect(&self, _port: Box<dyn ConsolePort>) -> Result<Box<dyn Flasher>, FlashError> {
        Err(FlashError::Other("unavailable".into()))
    }
}

/// Holds nothing.
#[derive(Debug)]
struct NoSleep;

impl SleepGuard for NoSleep {
    fn hold(&self, _why: &str) -> Box<dyn Send> {
        Box::new(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_image_is_looked_for_where_each_bundle_puts_it() {
        let app = Path::new("/Applications/MASS80 Manager.app/Contents");
        assert_eq!(
            bundled_dirs(&app.join("MacOS").join("m80d"), "macos"),
            [app.join("Resources").join("firmware")]
        );
        let install = Path::new("C:/Program Files/MASS80 Manager");
        assert_eq!(
            bundled_dirs(&install.join("m80d.exe"), "windows"),
            [install.join("firmware")]
        );
        // The .deb (/usr) and the AppImage ($APPDIR/usr): the sidecars in bin/, the resources in lib/<productName>/.
        for prefix in [Path::new("/usr"), Path::new("/tmp/.mount_MASS80abc/usr")] {
            assert_eq!(
                bundled_dirs(&prefix.join("bin").join("m80d"), "linux"),
                [
                    prefix.join("bin").join("firmware"),
                    prefix.join("lib").join("MASS80 Manager").join("firmware"),
                ]
            );
        }
        assert!(bundled_dirs(Path::new("m80d"), "linux").len() <= 1);
        assert!(bundled_dirs(Path::new("/"), "macos").is_empty());
    }
}
