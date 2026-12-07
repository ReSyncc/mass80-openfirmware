//! Persistence: the `[theme]` config section (the two slots and the active scope, as power keeps
//! its policy slots) and the user theme store (one source file `<id>.json` per user theme in the
//! service's data directory).
//!
//! ```toml
//! [theme]
//! scope = "global"            # active slot: "global" | "this_computer"
//! global = "graphite"         # the global slot's theme id (absent: graphite)
//!
//! [theme.computers]           # "this computer"'s slot, keyed by this install's link.host_id
//! 0123456789abcdef0123456789abcdef = "dusk"   # ("local" when there is none); absent: never used
//! ```
//!
//! Writing rewrites only the `[theme]` tables of config.toml (comments inside them are not kept;
//! everything else is), checks that the result parses back to the same configuration and replaces
//! the file atomically. Theme files are written to a temporary file next to the target and renamed
//! into place, so no partial file is ever left.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use m80_ipc::api::theme::Scope;
use serde::{Deserialize, Serialize};

/// The default theme (and the fallback for a slot naming a missing or invalid theme).
pub const DEFAULT_THEME: &str = "graphite";
/// Largest theme file read (`theme.import`, the store).
pub const MAX_FILE_BYTES: u64 = 64 * 1024;

/// `[theme]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeSection {
    /// Active slot.
    pub scope: Scope,
    /// The global slot's theme id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global: Option<String>,
    /// "This computer"'s slot per host key (other installs' entries are kept as they are).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub computers: BTreeMap<String, String>,
}

/// Validator for [`crate::feature::ConfigSection`] (types only: a slot naming an unknown theme
/// is not an error, it gives graphite until it is set again).
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let _: ThemeSection = v.clone().try_into().map_err(|e| e.to_string())?;
    Ok(())
}

/// The slots and the active scope of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slots {
    /// Active scope.
    pub scope: Scope,
    /// The global slot.
    pub global: String,
    /// This computer's slot (`None`: never used; it follows the global one until it is).
    pub this_computer: Option<String>,
}

impl Default for Slots {
    fn default() -> Slots {
        Slots {
            scope: Scope::Global,
            global: DEFAULT_THEME.into(),
            this_computer: None,
        }
    }
}

impl Slots {
    /// The theme id `slot` puts in effect: this computer's slot reads as the global one while it
    /// was never set.
    pub fn id(&self, slot: Scope) -> &str {
        match slot {
            Scope::Global => &self.global,
            Scope::ThisComputer => self.this_computer.as_deref().unwrap_or(&self.global),
        }
    }

    /// The active slot's theme id.
    pub fn active_id(&self) -> &str {
        self.id(self.scope)
    }

    /// These slots with `slot` set to `id` and the scope as it is (`theme.set {"id", "slot"}`,
    /// gaps1 "Row 7"). Setting the active slot is `theme.set {"id"}`; setting the inactive one
    /// leaves the theme in effect as it is. For that, an edit of the global slot while this
    /// computer's scope is active and its slot was never set (a configuration written by hand or
    /// before this rule) first stores this computer's slot as the copy of the global one it reads
    /// as, as the slot is a copy of the global one from its first use (the imaging feature's
    /// `State::copy_before` does the same for the wallpaper slots).
    pub fn with_slot(&self, slot: Scope, id: &str) -> Slots {
        let mut n = self.clone();
        match slot {
            Scope::Global => {
                if n.scope == Scope::ThisComputer && n.this_computer.is_none() {
                    n.this_computer = Some(n.global.clone());
                }
                n.global = id.to_owned();
            }
            Scope::ThisComputer => n.this_computer = Some(id.to_owned()),
        }
        n
    }
}

impl ThemeSection {
    /// This computer's slots.
    pub fn slots(&self, host_key: &str) -> Slots {
        Slots {
            scope: self.scope,
            global: self.global.clone().unwrap_or_else(|| DEFAULT_THEME.into()),
            this_computer: self.computers.get(host_key).cloned(),
        }
    }

    /// This section with this computer's slots set to `s`.
    pub fn with_slots(&self, s: &Slots, host_key: &str) -> ThemeSection {
        let mut n = self.clone();
        n.scope = s.scope;
        n.global = Some(s.global.clone());
        match &s.this_computer {
            Some(id) => n.computers.insert(host_key.to_owned(), id.clone()),
            None => n.computers.remove(host_key),
        };
        n
    }

    /// This section with every slot naming `from` (other installs' too) pointing at `to`.
    pub fn repointed(&self, from: &str, to: &str) -> ThemeSection {
        let mut n = self.clone();
        if n.global.as_deref() == Some(from) {
            n.global = Some(to.to_owned());
        }
        for v in n.computers.values_mut() {
            if v == from {
                *v = to.to_owned();
            }
        }
        n
    }
}

// ---- config.toml ---------------------------------------------------------------------------

/// Writes `section` as the `[theme]` tables of the config file at `path` (created if missing)
/// through the service's one config writer ([`crate::config::edit_section`]: under its lock,
/// from the file as it is now, so a concurrent write of another feature's section is kept),
/// keeping the rest; refuses (file unchanged) unless the result parses back to the old
/// configuration with the new section. Returns the previous `[theme]` value (`None`: there was
/// none) for [`restore`].
pub fn write_section(path: &Path, section: &ThemeSection) -> Result<Option<toml::Value>, String> {
    crate::config::edit_section(path, "theme", |_| Ok(Some(section)))
}

/// Puts back the `[theme]` value [`write_section`] replaced (best effort), the same way: other
/// sections, including any written in the meantime, stay as they are.
pub fn restore(path: &Path, previous: Option<toml::Value>) {
    if let Err(e) = crate::config::edit_section(path, "theme", |_| Ok(previous)) {
        tracing::warn!(path = %path.display(), error = %e, "could not restore [theme] in the config file");
    }
}

// ---- files ---------------------------------------------------------------------------------

/// The temporary file [`write_atomic`] uses for `path` (same directory, hidden, `.tmp`).
fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.m80d-tmp"))
}

/// Writes `data` to a temporary file next to `path` and renames it into place; on failure no
/// temporary file is left and `path` is unchanged.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = temp_path(path);
    let r = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// The file of user theme `id` in the store.
pub fn theme_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

/// One file found in the store: its id (the file stem) and its bytes, or why it could not be read.
pub type StoredFile = (String, Result<Vec<u8>, String>);

/// The store's `<id>.json` files whose stem is a valid theme id, sorted by id. A missing
/// directory is an empty store.
pub fn read_store(dir: &Path) -> Vec<StoredFile> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                tracing::warn!(dir = %dir.display(), error = %e, "theme store unreadable");
            }
            return vec![];
        }
    };
    let mut out: Vec<StoredFile> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_name()?.to_str()?.strip_suffix(".json")?.to_owned();
            if !super::source::valid_id(&id) {
                return None;
            }
            let data = match std::fs::metadata(&p) {
                Ok(m) if m.is_dir() => return None,
                Ok(m) if m.len() > MAX_FILE_BYTES => Err("larger than 64 KiB".to_string()),
                Ok(_) => std::fs::read(&p).map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            Some((id, data))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn slots_round_trip_through_the_section() {
        let s = ThemeSection::default();
        assert_eq!(s.slots("abc"), Slots::default());
        let mine = Slots {
            scope: Scope::ThisComputer,
            global: "slate".into(),
            this_computer: Some("dusk".into()),
        };
        let s2 = s.with_slots(&mine, "abc");
        assert_eq!(s2.slots("abc"), mine);
        assert_eq!(s2.slots("abc").active_id(), "dusk");
        // another install does not see this computer's slot
        assert_eq!(s2.slots("def").this_computer, None);
        assert_eq!(s2.slots("def").active_id(), "slate");
        let r = s2.repointed("dusk", "graphite");
        assert_eq!(r.slots("abc").this_computer.as_deref(), Some("graphite"));
        let cleared = s2.with_slots(
            &Slots {
                this_computer: None,
                ..mine
            },
            "abc",
        );
        assert!(cleared.computers.is_empty());
        assert_eq!(cleared.slots("abc").active_id(), "slate");
    }

    #[test]
    fn with_slot_keeps_the_scope_and_the_theme_in_effect() {
        let g = |scope, global: &str, mine: Option<&str>| Slots {
            scope,
            global: global.into(),
            this_computer: mine.map(str::to_owned),
        };
        // the active slot: as theme.set {"id"}
        let s = g(Scope::Global, "graphite", None);
        assert_eq!(s.with_slot(Scope::Global, "paper"), g(Scope::Global, "paper", None));
        let s = g(Scope::ThisComputer, "graphite", Some("dusk"));
        assert_eq!(
            s.with_slot(Scope::ThisComputer, "paper"),
            g(Scope::ThisComputer, "graphite", Some("paper"))
        );
        // the inactive slot: the theme in effect stays
        let s = g(Scope::Global, "graphite", None);
        let n = s.with_slot(Scope::ThisComputer, "dusk");
        assert_eq!(n, g(Scope::Global, "graphite", Some("dusk")));
        assert_eq!(n.active_id(), "graphite");
        let s = g(Scope::ThisComputer, "graphite", Some("dusk"));
        let n = s.with_slot(Scope::Global, "paper");
        assert_eq!(n, g(Scope::ThisComputer, "paper", Some("dusk")));
        assert_eq!(n.active_id(), "dusk");
        // this computer's scope active, its slot never set (a hand-written or older config): the
        // copy it reads as is stored first, so it still shows graphite
        let s = g(Scope::ThisComputer, "graphite", None);
        assert_eq!(s.active_id(), "graphite");
        let n = s.with_slot(Scope::Global, "paper");
        assert_eq!(n, g(Scope::ThisComputer, "paper", Some("graphite")));
        assert_eq!(n.active_id(), "graphite");
        assert_eq!((n.id(Scope::Global), n.id(Scope::ThisComputer)), ("paper", "graphite"));
        // ... but not while the global scope is active (this computer's slot keeps following it)
        let s = g(Scope::Global, "graphite", None);
        assert_eq!(s.with_slot(Scope::Global, "paper").this_computer, None);
        assert_eq!(s.id(Scope::ThisComputer), "graphite");
    }

    #[test]
    fn section_validation() {
        let ok: toml::Value =
            toml::from_str("scope = \"this_computer\"\nglobal = \"x\"\n[computers]\nlocal = \"dusk\"\n").unwrap();
        assert!(validate_section(&ok).is_ok());
        for bad in ["scope = \"mine\"\n", "global = 1\n", "colour = \"x\"\n", "[computers]\nlocal = 2\n"] {
            let v: toml::Value = toml::from_str(bad).unwrap();
            assert!(validate_section(&v).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn rewriting_keeps_the_rest_of_the_file() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        let text = "# mine\n[link]\nendpoint = \"tcp://127.0.0.1:1\" # emulator\n\n[theme]\nscope = \"global\"\n[theme.computers]\nold = \"slate\"\n\n[time]\nsync_interval_secs = 600\n";
        std::fs::write(&p, text).unwrap();
        let sec: ThemeSection = Config::load(&p).unwrap().section("theme").unwrap();
        let slots = Slots {
            scope: Scope::ThisComputer,
            global: "paper".into(),
            this_computer: Some("dusk".into()),
        };
        let new = sec.with_slots(&slots, "abc");
        let before = Config::load(&p).unwrap();
        let prev = write_section(&p, &new).unwrap();
        assert_eq!(prev, before.features.get("theme").cloned());
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.starts_with("# mine\n[link]\n"), "{written}");
        assert!(written.contains("# emulator") && written.contains("sync_interval_secs = 600"));
        let c = Config::load(&p).unwrap();
        let back: ThemeSection = c.section("theme").unwrap();
        assert_eq!(back, new);
        assert_eq!(back.computers.get("old").map(String::as_str), Some("slate"));
        assert_eq!(c.time.sync_interval_secs, 600);
        // restore puts the old [theme] back (and only that: the rest of the file stays)
        restore(&p, prev);
        assert_eq!(Config::load(&p).unwrap(), before);
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.starts_with("# mine\n[link]\n") && written.contains("# emulator"), "{written}");
        // missing file and directory: created (and the section removed again by restore)
        let p2 = t.path().join("sub/config.toml");
        assert_eq!(write_section(&p2, &new).unwrap(), None);
        assert_eq!(Config::load(&p2).unwrap().section::<ThemeSection>("theme").unwrap(), new);
        restore(&p2, None);
        assert!(!Config::load(&p2).unwrap().features.contains_key("theme"));
        // an inline table we cannot rewrite: refused, file unchanged
        let p3 = t.path().join("inline.toml");
        let odd = "theme = { scope = \"global\" }\n";
        std::fs::write(&p3, odd).unwrap();
        assert!(write_section(&p3, &new).is_err());
        assert_eq!(std::fs::read_to_string(&p3).unwrap(), odd);
    }

    #[test]
    fn store_listing_and_atomic_writes() {
        let t = tempfile::tempdir().unwrap();
        assert!(read_store(&t.path().join("missing")).is_empty());
        write_atomic(&theme_file(t.path(), "b-theme"), b"{}").unwrap();
        write_atomic(&theme_file(t.path(), "a"), b"[]").unwrap();
        std::fs::write(t.path().join("Not-An-Id.json"), b"{}").unwrap();
        std::fs::write(t.path().join("notes.txt"), b"x").unwrap();
        std::fs::write(t.path().join(".a.json.m80d-tmp"), b"x").unwrap();
        std::fs::create_dir(t.path().join("dir.json")).unwrap();
        std::fs::write(t.path().join("big.json"), vec![b' '; 64 * 1024 + 1]).unwrap();
        let got = read_store(t.path());
        let ids: Vec<&str> = got.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["a", "b-theme", "big"]);
        assert_eq!(got[0].1.as_deref().unwrap(), b"[]");
        assert!(got[2].1.as_ref().unwrap_err().contains("64 KiB"));
        // a failed write leaves neither the target nor a temporary file
        let nowhere = t.path().join("no/such/dir/x.json");
        assert!(write_atomic(&nowhere, b"{}").is_err());
        assert!(!temp_path(&nowhere).exists());
    }
}
