//! The wallpaper state in memory and its rules (README "Wallpapers on the computer", "Scope", "The
//! theme's default wallpaper", "The theme section keys"; `ipc.md`): how a slot reads, what
//! `imaging.get` returns, the theme section's keys, and what an edit makes of a slot. No I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use m80_ipc::api::imaging::{Scope, Wallpaper, Wallpapers};
use m80_ipc::rpc::{code, ErrorObject};
use serde_json::json;

use super::keys::WallpaperKeys;
use super::starters;
use super::store::{self, ImagingSection, SlotConfig, MAX_LIST};
use crate::features::profile::SectionAsset;

/// The `sha256` reported for a stored picture whose file has gone since before this start (its hash is
/// not known any more: `library.json` keeps names only).
pub const UNKNOWN_SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// `-32602` naming the offending param in `data.key`.
pub fn invalid(key: &str, message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, message).with_data(json!({ "key": key }))
}

/// `-32602` with `data.key` and `data.reason`.
pub fn invalid_why(key: &str, reason: &str, message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, message)
        .with_data(json!({ "key": key, "reason": reason }))
}

/// `-32004`.
pub fn io_error(message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::IO_ERROR, message)
}

/// The feature's state.
#[derive(Debug, Clone)]
pub struct State {
    /// The wallpaper store.
    pub dir: PathBuf,
    /// This computer's key in `[imaging.computers]`.
    pub host_key: String,
    /// `[imaging]` as last loaded or written.
    pub config: ImagingSection,
    /// The stored pictures: id → SHA-256 of the file.
    pub pictures: BTreeMap<String, [u8; 32]>,
    /// `library.json`'s names.
    pub names: BTreeMap<String, String>,
    /// The starters' device files known so far: id → SHA-256 (from the store until processed).
    pub starters: BTreeMap<String, [u8; 32]>,
}

/// How a slot reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// Rotation order: starters and picture ids, no id twice.
    pub ids: Vec<String>,
    /// The interval.
    pub rotate_s: u32,
    /// Never written: the theme's default.
    pub default: bool,
}

/// What an edit does to a slot (the three editing methods).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Append (no change if listed).
    Add(String),
    /// Take out (no change if not listed).
    Remove(String),
    /// Replace the list and / or the interval.
    Set {
        wallpapers: Option<Vec<String>>,
        rotate_s: Option<u32>,
    },
}

impl State {
    /// The stored value of a slot (None: never written).
    pub fn slot(&self, s: Scope) -> Option<&SlotConfig> {
        match s {
            Scope::Global => self.config.global.as_ref(),
            Scope::ThisComputer => self.config.computers.get(&self.host_key),
        }
    }

    /// `config` with this computer's slot `s` set to `value`.
    pub fn with_slot(&self, mut config: ImagingSection, s: Scope, value: SlotConfig) -> ImagingSection {
        match s {
            Scope::Global => config.global = Some(value),
            Scope::ThisComputer => {
                config.computers.insert(self.host_key.clone(), value);
            }
        }
        config
    }

    /// A slot as it reads (README "Scope", "The theme's default wallpaper"): its stored list; the
    /// this-computer slot while never written reads as the global one; a slot that reads as never written
    /// is `[default_wallpaper]` (a starter) or empty, with no rotation. Ids that name nothing a slot can
    /// hold, and repeats, are left out.
    pub fn resolve(&self, s: Scope, default_wallpaper: Option<&str>) -> Resolved {
        let stored = self
            .slot(s)
            .or_else(|| (s == Scope::ThisComputer).then(|| self.slot(Scope::Global)).flatten());
        match stored {
            Some(c) => {
                let mut seen = BTreeSet::new();
                let ids = c
                    .wallpapers
                    .iter()
                    .filter(|id| starters::is_starter(id) || store::picture_id(id))
                    .filter(|id| seen.insert(id.as_str()))
                    .take(MAX_LIST)
                    .cloned()
                    .collect();
                Resolved {
                    ids,
                    rotate_s: c.rotate_s,
                    default: false,
                }
            }
            None => Resolved {
                ids: default_wallpaper
                    .filter(|id| starters::is_starter(id))
                    .map(|id| vec![id.to_owned()])
                    .unwrap_or_default(),
                rotate_s: 0,
                default: true,
            },
        }
    }

    /// What this computer's slot must be stored as before an edit of slot `edited` that leaves `active`
    /// the active scope (README "Scope", `slot`: editing the inactive slot changes no section and sends
    /// no notification). While never written, this computer's slot reads as the global one, so an edit
    /// of the global slot while this computer's scope is active would change what it shows: such an
    /// edit first stores this computer's slot as the copy it reads as now (the global list and
    /// interval, or the theme's default while the global slot was never written either), as the
    /// theme's slot is a copy of the global one from its first use. None otherwise.
    pub fn copy_before(
        &self,
        edited: Scope,
        active: Scope,
        default_wallpaper: Option<&str>,
    ) -> Option<SlotConfig> {
        if edited != Scope::Global
            || active != Scope::ThisComputer
            || self.slot(Scope::ThisComputer).is_some()
        {
            return None;
        }
        let r = self.resolve(Scope::ThisComputer, default_wallpaper);
        Some(SlotConfig {
            wallpapers: r.ids,
            rotate_s: r.rotate_s,
        })
    }

    /// Every id any slot of `config` lists (every install's).
    pub fn referenced(config: &ImagingSection) -> BTreeSet<String> {
        config.lists().flatten().cloned().collect()
    }

    /// Whether `id` names a wallpaper: a starter, a stored picture, or a picture a slot lists (its file
    /// may have gone).
    pub fn known(&self, id: &str) -> bool {
        starters::is_starter(id)
            || self.pictures.contains_key(id)
            || (store::picture_id(id) && Self::referenced(&self.config).contains(id))
    }

    /// One wallpaper as `ipc.md` describes it.
    pub fn wallpaper(&self, id: &str) -> Wallpaper {
        if let Some(s) = starters::starters().iter().find(|s| s.id == id) {
            return Wallpaper {
                id: id.to_owned(),
                name: s.name.clone(),
                starter: true,
                sha256: self
                    .starters
                    .get(id)
                    .map_or_else(|| UNKNOWN_SHA.to_owned(), |h| store::hex(h)),
                missing: false,
            };
        }
        let name = self
            .names
            .get(id)
            .cloned()
            .unwrap_or_else(|| "Picture".into());
        match self.pictures.get(id) {
            Some(h) => Wallpaper {
                id: id.to_owned(),
                name,
                starter: false,
                sha256: store::hex(h),
                missing: false,
            },
            None => Wallpaper {
                id: id.to_owned(),
                name,
                starter: false,
                sha256: UNKNOWN_SHA.to_owned(),
                missing: true,
            },
        }
    }

    /// `Wallpapers` for slot `slot` while `scope` is active.
    pub fn view(&self, scope: Scope, slot: Scope, default_wallpaper: Option<&str>) -> Wallpapers {
        let r = self.resolve(slot, default_wallpaper);
        Wallpapers {
            scope,
            slot,
            wallpapers: r.ids.iter().map(|id| self.wallpaper(id)).collect(),
            rotate_s: r.rotate_s,
            default: r.default,
            starters: starters::starters()
                .iter()
                .map(|s| self.wallpaper(&s.id))
                .collect(),
        }
    }

    /// The SHA-256 and local file of a wallpaper whose device file is known.
    fn file(&self, id: &str) -> Option<([u8; 32], PathBuf)> {
        if starters::is_starter(id) {
            self.starters
                .get(id)
                .map(|h| (*h, store::starter_file(&self.dir, id)))
        } else {
            self.pictures
                .get(id)
                .map(|h| (*h, store::picture_file(&self.dir, id)))
        }
    }

    /// The theme section's keys for `scope` (README "The theme section keys"): each listed wallpaper's
    /// hash in list order, missing files left out, at most 64; the interval only with at least one entry;
    /// one asset per distinct hash.
    pub fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys {
        let r = self.resolve(scope, default_wallpaper);
        let mut keys = WallpaperKeys::default();
        let mut seen = BTreeSet::new();
        for id in &r.ids {
            let Some((sha, local)) = self.file(id) else {
                continue; // a missing file (logged at start), or a starter not processed yet
            };
            if keys.wp.len() == MAX_LIST {
                break;
            }
            keys.wp.push(sha);
            if seen.insert(sha) {
                keys.assets.push(SectionAsset {
                    remote: format!("{}/{}", m80_image::WALLPAPER_DIR, store::hex(&sha)),
                    sha256: sha,
                    size: store::FILE_BYTES,
                    local,
                });
            }
        }
        keys.rotate_s = if keys.wp.is_empty() { 0 } else { r.rotate_s };
        keys
    }

    /// Slot `s` after `edit`, starting from how it reads (the first write stores the default or the
    /// global copy); None when nothing changes. Errors are `ipc.md`'s for the edit's params.
    pub fn edited(
        &self,
        s: Scope,
        default_wallpaper: Option<&str>,
        edit: &Edit,
    ) -> Result<Option<SlotConfig>, ErrorObject> {
        let now = self.resolve(s, default_wallpaper);
        let written = self.slot(s).is_some();
        let mut next = SlotConfig {
            wallpapers: now.ids.clone(),
            rotate_s: now.rotate_s,
        };
        match edit {
            Edit::Add(id) => {
                if now.ids.contains(id) {
                    return Ok(None);
                }
                if now.ids.len() >= MAX_LIST {
                    return Err(invalid_why(
                        "wallpapers",
                        "full",
                        format!("the list already holds {MAX_LIST} wallpapers"),
                    ));
                }
                next.wallpapers.push(id.clone());
            }
            Edit::Remove(id) => {
                if !now.ids.contains(id) {
                    return Ok(None);
                }
                next.wallpapers.retain(|x| x != id);
            }
            Edit::Set {
                wallpapers,
                rotate_s,
            } => {
                if let Some(list) = wallpapers {
                    let mut seen = BTreeSet::new();
                    for (i, id) in list.iter().enumerate() {
                        let key = format!("wallpapers[{i}]");
                        if !self.known(id) {
                            return Err(invalid_why(&key, "unknown", format!("unknown wallpaper {id:?}")));
                        }
                        if !seen.insert(id.as_str()) {
                            return Err(invalid_why(&key, "duplicate", format!("{id:?} is listed twice")));
                        }
                    }
                    if list.len() > MAX_LIST {
                        return Err(invalid_why(
                            "wallpapers",
                            "full",
                            format!("more than {MAX_LIST} wallpapers"),
                        ));
                    }
                    next.wallpapers = list.clone();
                }
                if let Some(r) = rotate_s {
                    if !store::valid_rotate(*r) {
                        return Err(invalid(
                            "rotate_s",
                            format!(
                                "\"rotate_s\" must be 0 or {}..{}",
                                store::ROTATE_MIN,
                                store::ROTATE_MAX
                            ),
                        ));
                    }
                    next.rotate_s = *r;
                }
                if wallpapers.is_none() && rotate_s.is_none() {
                    return Ok(None);
                }
                if written && self.slot(s) == Some(&next) {
                    return Ok(None);
                }
                return Ok(Some(next));
            }
        }
        Ok(Some(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAKE: &str = "c3530fdc473fe032";

    fn state(config: ImagingSection) -> State {
        State {
            dir: PathBuf::from("/store"),
            host_key: "local".into(),
            config,
            pictures: BTreeMap::from([(LAKE.to_owned(), [7; 32])]),
            names: BTreeMap::from([(LAKE.to_owned(), "Lake at dusk".to_owned())]),
            starters: starters::starters()
                .iter()
                .enumerate()
                .map(|(i, s)| (s.id.clone(), [i as u8 + 1; 32]))
                .collect(),
        }
    }

    fn slot(ids: &[&str], rotate_s: u32) -> SlotConfig {
        SlotConfig {
            wallpapers: ids.iter().map(|s| s.to_string()).collect(),
            rotate_s,
        }
    }

    #[test]
    fn slots_read_as_written_as_the_global_copy_or_as_the_default() {
        let none = state(ImagingSection::default());
        let r = none.resolve(Scope::Global, Some("orbit"));
        assert_eq!((r.ids.clone(), r.rotate_s, r.default), (vec!["orbit".to_owned()], 0, true));
        assert_eq!(none.resolve(Scope::ThisComputer, Some("orbit")), r);
        assert!(none.resolve(Scope::Global, Some("dunes")).ids.is_empty(), "not a starter");
        assert!(none.resolve(Scope::Global, None).ids.is_empty());
        let g = state(ImagingSection {
            global: Some(slot(&["contour", LAKE], 3600)),
            ..Default::default()
        });
        let r = g.resolve(Scope::ThisComputer, Some("orbit"));
        assert_eq!((r.ids, r.rotate_s, r.default), (vec!["contour".into(), LAKE.into()], 3600, false));
        // written explicitly empty: no wallpaper, not the default
        let empty = state(ImagingSection {
            global: Some(slot(&[], 0)),
            ..Default::default()
        });
        let r = empty.resolve(Scope::Global, Some("orbit"));
        assert!(r.ids.is_empty() && !r.default);
        // another install's slot is not this computer's
        let other = state(ImagingSection {
            computers: BTreeMap::from([("other".to_owned(), slot(&["tide"], 0))]),
            ..Default::default()
        });
        assert_eq!(other.resolve(Scope::ThisComputer, Some("fold")).ids, ["fold"]);
        // junk and repeats are left out
        let junk = state(ImagingSection {
            global: Some(slot(&["contour", "nope", "contour", "0123456789abcdef"], 0)),
            ..Default::default()
        });
        assert_eq!(junk.resolve(Scope::Global, None).ids, ["contour", "0123456789abcdef"]);
    }

    #[test]
    fn views_report_names_hashes_and_missing_files() {
        let s = state(ImagingSection {
            global: Some(slot(&["contour", LAKE, "0123456789abcdef"], 3600)),
            ..Default::default()
        });
        let v = s.view(Scope::Global, Scope::Global, Some("contour"));
        assert_eq!(v.wallpapers.len(), 3);
        assert_eq!(v.wallpapers[0].name, "Contour");
        assert!(v.wallpapers[0].starter);
        assert_eq!(v.wallpapers[1].name, "Lake at dusk");
        assert_eq!(v.wallpapers[1].sha256, "07".repeat(32));
        assert!(!v.wallpapers[1].missing);
        assert!(v.wallpapers[2].missing);
        assert_eq!(v.wallpapers[2].name, "Picture");
        assert_eq!(v.starters.len(), 6);
        assert_eq!((v.rotate_s, v.default), (3600, false));
        // keys: the missing file is left out; one asset per distinct hash
        let k = s.keys(Scope::Global, None);
        assert_eq!(k.wp, [[1; 32], [7; 32]]);
        assert_eq!(k.rotate_s, 3600);
        assert_eq!(k.assets.len(), 2);
        assert_eq!(k.assets[1].remote, format!("/cache/wallpapers/{}", "07".repeat(32)));
        assert_eq!(k.assets[1].size, 460_812);
        assert_eq!(k.assets[1].local, PathBuf::from(format!("/store/{LAKE}.m80i")));
        assert_eq!(k.assets[0].local, PathBuf::from("/store/starter-contour.m80i"));
        // nothing usable: no keys, no interval
        let gone = state(ImagingSection {
            global: Some(slot(&["0123456789abcdef"], 3600)),
            ..Default::default()
        });
        assert_eq!(gone.keys(Scope::Global, None), WallpaperKeys::default());
    }

    #[test]
    fn edits_start_from_how_the_slot_reads() {
        let s = state(ImagingSection::default());
        // the first add stores [default, new]
        let e = s.edited(Scope::Global, Some("orbit"), &Edit::Add(LAKE.into())).unwrap();
        assert_eq!(e, Some(slot(&["orbit", LAKE], 0)));
        // adding what is listed, removing what is not: nothing changes
        assert_eq!(s.edited(Scope::Global, Some("orbit"), &Edit::Add("orbit".into())).unwrap(), None);
        assert_eq!(s.edited(Scope::Global, Some("orbit"), &Edit::Remove("tide".into())).unwrap(), None);
        assert_eq!(
            s.edited(Scope::Global, Some("orbit"), &Edit::Remove("orbit".into())).unwrap(),
            Some(slot(&[], 0))
        );
        // set on a never-written slot stores even the same list
        let same = Edit::Set {
            wallpapers: Some(vec!["orbit".into()]),
            rotate_s: None,
        };
        assert_eq!(s.edited(Scope::Global, Some("orbit"), &same).unwrap(), Some(slot(&["orbit"], 0)));
        let g = state(ImagingSection {
            global: Some(slot(&["contour", LAKE], 3600)),
            ..Default::default()
        });
        // the this-computer slot starts as the global copy
        let r0 = Edit::Set {
            wallpapers: None,
            rotate_s: Some(0),
        };
        assert_eq!(g.edited(Scope::ThisComputer, None, &r0).unwrap(), Some(slot(&["contour", LAKE], 0)));
        let unchanged = Edit::Set {
            wallpapers: None,
            rotate_s: Some(3600),
        };
        assert_eq!(g.edited(Scope::Global, None, &unchanged).unwrap(), None);
        let scope_only = Edit::Set {
            wallpapers: None,
            rotate_s: None,
        };
        assert_eq!(g.edited(Scope::ThisComputer, None, &scope_only).unwrap(), None);
    }

    #[test]
    fn an_edit_of_the_global_slot_first_stores_this_computers_copy() {
        let g = state(ImagingSection {
            global: Some(slot(&["contour", LAKE, "nope"], 3600)),
            ..Default::default()
        });
        let (gl, tc) = (Scope::Global, Scope::ThisComputer);
        // this computer's scope active, its slot never written: the copy it reads as
        assert_eq!(g.copy_before(gl, tc, Some("orbit")), Some(slot(&["contour", LAKE], 3600)));
        // nothing to store: the global scope is active, or this computer's slot is edited, or written
        assert_eq!(g.copy_before(gl, gl, None), None);
        assert_eq!(g.copy_before(tc, tc, None), None);
        let written = state(ImagingSection {
            global: Some(slot(&["contour"], 0)),
            computers: BTreeMap::from([("local".to_owned(), slot(&[], 0))]),
        });
        assert_eq!(written.copy_before(gl, tc, None), None);
        // another install's slot is not this computer's
        let other = state(ImagingSection {
            global: Some(slot(&["tide"], 0)),
            computers: BTreeMap::from([("other".to_owned(), slot(&["fold"], 0))]),
        });
        assert_eq!(other.copy_before(gl, tc, None), Some(slot(&["tide"], 0)));
        // both never written: the theme's default this computer shows, now stored
        let none = state(ImagingSection::default());
        assert_eq!(none.copy_before(gl, tc, Some("orbit")), Some(slot(&["orbit"], 0)));
        assert_eq!(none.copy_before(gl, tc, Some("dunes")), Some(slot(&[], 0)));
    }

    #[test]
    fn edits_refuse_what_ipc_md_refuses() {
        let s = state(ImagingSection::default());
        let set = |list: &[&str], r: Option<u32>| Edit::Set {
            wallpapers: Some(list.iter().map(|x| x.to_string()).collect()),
            rotate_s: r,
        };
        let err = |e: Edit| s.edited(Scope::Global, None, &e).unwrap_err();
        let d = |e: ErrorObject| e.data.unwrap();
        assert_eq!(
            d(err(set(&["contour", "0000000000000000"], None))),
            json!({"key": "wallpapers[1]", "reason": "unknown"})
        );
        assert_eq!(
            err(set(&["contour", "0000000000000000"], None)).message,
            "unknown wallpaper \"0000000000000000\""
        );
        assert_eq!(
            d(err(set(&["contour", "tide", "contour"], None))),
            json!({"key": "wallpapers[2]", "reason": "duplicate"})
        );
        for bad in [1, 59, 604_801] {
            assert_eq!(d(err(set(&[], Some(bad)))), json!({"key": "rotate_s"}));
        }
        assert!(s.edited(Scope::Global, None, &set(&[], Some(60))).is_ok());
        assert!(s.edited(Scope::Global, None, &set(&[], Some(604_800))).is_ok());
        // full: 64 listed (a hand-written config may hold 64 picture ids)
        let ids: Vec<String> = (0..64).map(|i| format!("{i:016x}")).collect();
        let full = state(ImagingSection {
            global: Some(SlotConfig {
                wallpapers: ids.clone(),
                rotate_s: 0,
            }),
            ..Default::default()
        });
        let e = full.edited(Scope::Global, None, &Edit::Add("tide".into())).unwrap_err();
        assert_eq!(e.data.unwrap(), json!({"key": "wallpapers", "reason": "full"}));
        let mut more = ids;
        more.push("tide".into());
        let e = full
            .edited(
                Scope::Global,
                None,
                &Edit::Set {
                    wallpapers: Some(more),
                    rotate_s: None,
                },
            )
            .unwrap_err();
        assert_eq!(e.data.unwrap(), json!({"key": "wallpapers", "reason": "full"}));
        // a listed picture whose file has gone is still known (it can be reordered or removed)
        assert!(full.known("0000000000000005") && !s.known("0000000000000005"));
    }
}
