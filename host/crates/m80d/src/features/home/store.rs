//! The layout in force, persisted in `[home]`, the profile section `home` it makes, and the watch
//! behind [`super::layout()`] and the `home` notification.
//!
//! One change ([`Store::set`]), in the contract's order (`ipc.md` "Clarifications", atomicity):
//! validate (the caller), persist (`[home]` through the service's one config writer), swap,
//! `changed("home")` when the section's bytes changed, notify (the watch). A failed write changes
//! nothing and sends nothing; an identical layout writes nothing and sends nothing.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde_json::Value;
use tokio::sync::watch;

use super::config::{self as cfg, SECTION};
use super::layout::HomeLayout;
use super::rules;
use crate::features::profile::{ProfileSections, SectionContent, SectionError, SectionProvider};

/// The profile section: `home.cbor`.
pub const SECTION_NAME: &str = "home";
/// Size limit of `home.cbor` (the profiles contract's allocation).
pub const MAX_BYTES: usize = 1024;

/// Why [`Store::set`] changed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetError {
    /// The configuration file could not be written.
    Save(String),
}

/// This computer's Home layout.
#[derive(Debug)]
pub struct Store {
    /// The layout in force (what `build` encodes).
    state: Mutex<HomeLayout>,
    /// The same, for [`super::layout()`] and the notification; sent after each change.
    watch: watch::Sender<HomeLayout>,
    /// Serialises changes (a `set` and an import never interleave their write and swap).
    write: Mutex<()>,
    /// The config file (set at start; until then changes are kept in memory only).
    config_path: OnceLock<PathBuf>,
    /// The profile feature's registry (set at start when there is one).
    sections: OnceLock<Arc<ProfileSections>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Store {
    /// `layout` in force, kept in memory until [`set_config_path`](Self::set_config_path).
    pub fn new(layout: HomeLayout) -> Store {
        Store {
            state: Mutex::new(layout.clone()),
            watch: watch::channel(layout).0,
            write: Mutex::new(()),
            config_path: OnceLock::new(),
            sections: OnceLock::new(),
        }
    }

    /// The layout the loaded configuration holds (`[home]`; the defaults when absent, or when it
    /// is invalid, which config validation refuses before a service starts).
    pub fn from_config(c: &crate::config::Config) -> Store {
        let layout = match c.features.get(SECTION) {
            None => HomeLayout::default(),
            Some(v) => cfg::from_section(v).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "[home]: using the defaults");
                HomeLayout::default()
            }),
        };
        Store::new(layout)
    }

    /// Where changes are persisted (once, at start).
    pub fn set_config_path(&self, p: PathBuf) {
        let _ = self.config_path.set(p);
    }

    /// The profile feature's registry to tell about changes (once, at start).
    pub fn set_sections(&self, s: Arc<ProfileSections>) {
        let _ = self.sections.set(s);
    }

    /// The layout in force.
    pub fn get(&self) -> HomeLayout {
        lock(&self.state).clone()
    }

    /// A receiver of the layout in force: woken by every change, and only by a change.
    pub fn subscribe(&self) -> watch::Receiver<HomeLayout> {
        self.watch.subscribe()
    }

    /// Makes `new` the layout (already validated): persists `[home]`, swaps, calls
    /// `changed("home")` when `home.cbor`'s bytes changed, then notifies. Nothing changes when the
    /// file cannot be written; an identical layout writes and sends nothing.
    pub fn set(&self, new: HomeLayout) -> Result<HomeLayout, SetError> {
        let _w = lock(&self.write);
        let old = self.get();
        if new == old {
            return Ok(old);
        }
        if let Some(path) = self.config_path.get() {
            write_section(path, &new).map_err(SetError::Save)?;
        }
        *lock(&self.state) = new.clone();
        if rules::section_bytes(&new) != rules::section_bytes(&old) {
            if let Some(s) = self.sections.get() {
                s.changed(SECTION_NAME);
            }
        }
        self.watch.send_replace(new.clone());
        tracing::info!(
            media = new.media,
            strips = new.widgets.len(),
            sound = new.sound,
            sound_level = new.sound_level,
            "home layout changed"
        );
        Ok(new)
    }
}

/// Writes `[home]` for `layout` through the service's one config writer, keeping every other
/// section (and dropping an older `clock_12h`).
fn write_section(path: &Path, layout: &HomeLayout) -> Result<(), String> {
    crate::config::edit_section(path, SECTION, |_| Ok(Some(cfg::to_section(layout)))).map(drop)
}

/// The `home` section provider (registered with the profile feature at start).
#[derive(Debug)]
pub struct HomeSectionProvider(pub Arc<Store>);

impl SectionProvider for HomeSectionProvider {
    fn name(&self) -> &'static str {
        SECTION_NAME
    }

    fn max_bytes(&self) -> usize {
        MAX_BYTES
    }

    /// `home.cbor` of the layout in force: always a section, no assets.
    fn build(&self) -> Result<Option<SectionContent>, SectionError> {
        Ok(Some(SectionContent {
            bytes: rules::section_bytes(&self.0.get()),
            assets: vec![],
        }))
    }

    /// The part `{"media", "widgets", "sound", "sound_level"}`; none for the defaults, which an
    /// archive without the part gives back on import (as the stats and deck parts do).
    fn export(&self) -> Result<Option<Value>, SectionError> {
        let l = self.0.get();
        Ok((l != HomeLayout::default()).then(|| rules::part_of(&l)))
    }

    /// `home.set`'s rules; the error names the offending member. Changes nothing.
    fn check_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        match part {
            None => Ok(()),
            Some(p) => rules::parse_part(p).map(drop).map_err(SectionError),
        }
    }

    /// Sets the part's layout; an archive without the part resets to the defaults.
    fn apply_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        let layout = match part {
            None => HomeLayout::default(),
            Some(p) => rules::parse_part(p).map_err(SectionError)?,
        };
        self.0.set(layout).map(drop).map_err(|SetError::Save(e)| {
            SectionError(format!("the configuration could not be written: {e}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::features::home::layout::Widget;
    use serde_json::json;

    fn strips() -> HomeLayout {
        HomeLayout {
            widgets: vec![Widget {
                kind: "stats".into(),
                keys: vec!["cpu".into(), "mem".into(), "cpu_temp".into()],
            }],
            ..HomeLayout::default()
        }
    }

    #[test]
    fn set_persists_counts_and_notifies_only_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[link]\nhost_name = \"x\"\n\n[home]\nclock_12h = true\n").unwrap();
        let s = Store::from_config(&Config::load(&path).unwrap());
        let reg = Arc::new(ProfileSections::default());
        s.set_config_path(path.clone());
        s.set_sections(reg.clone());
        let mut rx = s.subscribe();
        assert_eq!(s.set(HomeLayout::default()).unwrap(), HomeLayout::default());
        assert!(!rx.has_changed().unwrap(), "identical: nothing sent");
        assert_eq!(reg.changed_count(SECTION_NAME), 0);
        assert!(std::fs::read_to_string(&path).unwrap().contains("clock_12h"), "nothing written");

        s.set(strips()).unwrap();
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), strips());
        assert_eq!(reg.changed_count(SECTION_NAME), 1);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("clock_12h"), "never written: {text}");
        let c = Config::load(&path).unwrap();
        assert_eq!(c.link.host_name, "x", "other sections kept");
        assert_eq!(Store::from_config(&c).get(), strips());

        // the sound switches are not in home.cbor: no changed, but stored and sent
        let quiet = HomeLayout { sound: false, ..strips() };
        s.set(quiet.clone()).unwrap();
        assert_eq!(reg.changed_count(SECTION_NAME), 1);
        assert_eq!(*rx.borrow_and_update(), quiet);
        assert_eq!(Store::from_config(&Config::load(&path).unwrap()).get(), quiet);

        // a file that is not valid TOML cannot be rewritten: nothing changes, nothing is sent
        std::fs::write(&path, "not toml [").unwrap();
        assert!(matches!(s.set(HomeLayout::default()), Err(SetError::Save(_))));
        assert_eq!(s.get(), quiet);
        assert!(!rx.has_changed().unwrap());
        assert_eq!(reg.changed_count(SECTION_NAME), 1);
    }

    #[test]
    fn the_provider_builds_exports_and_imports() {
        let s = Arc::new(Store::new(HomeLayout::default()));
        let p = HomeSectionProvider(s.clone());
        assert_eq!((p.name(), p.max_bytes()), ("home", 1024));
        let c = p.build().unwrap().expect("always a section");
        assert_eq!(c.bytes, rules::section_bytes(&HomeLayout::default()));
        assert!(c.assets.is_empty());
        assert_eq!(p.export().unwrap(), None, "the defaults: no part");
        let part = rules::part_of(&strips());
        assert_eq!(
            part,
            json!({"media": true, "widgets": [{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]}],
                   "sound": true, "sound_level": true})
        );
        p.check_import(Some(&part)).unwrap();
        let e = p
            .check_import(Some(&json!({"widgets": [{"kind": "stats", "keys": ["cpu", "fan", "mem"]}]})))
            .unwrap_err();
        assert!(e.0.contains("widgets[0].keys[1]"), "{e}");
        assert_eq!(s.get(), HomeLayout::default(), "check changes nothing");
        p.apply_import(Some(&part)).unwrap();
        assert_eq!(s.get(), strips());
        assert_eq!(p.export().unwrap(), Some(part));
        p.apply_import(None).unwrap();
        assert_eq!(s.get(), HomeLayout::default(), "no part: the defaults");
    }
}
