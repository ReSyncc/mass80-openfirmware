//! The icon library that ships with the service (`host/assets/icons/library.json`, Lucide; contract
//! README "Lanes and ownership" for the format) and `deck.icons.search` (ipc.md).
//!
//! The file is embedded at build time and parsed on first use. Tests inject another library (the
//! contract's `fixtures/library_test.json`) with [`DeckLibrary`].

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use m80_ipc::api::deck::{IconInfo, IconsSearchResult};
use serde::Deserialize;

/// The embedded library.
const EMBEDDED: &[u8] = include_bytes!("../../../../../assets/icons/library.json");

/// A library to use instead of the embedded one (tests: `ServiceOptions::extensions`), as the
/// bytes of a `library.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckLibrary(pub Vec<u8>);

#[derive(Debug, Clone, Deserialize)]
struct File {
    format: u32,
    #[serde(default)]
    packs: Vec<serde_json::Value>,
    icons: Vec<Icon>,
    #[serde(default)]
    suggested: Vec<String>,
}

/// One icon.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Icon {
    /// `<pack>/<name>`.
    pub id: String,
    /// The words of the icon.
    pub name: String,
    /// The pack id.
    pub pack: String,
    /// Search words.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The SVG source.
    pub svg: String,
}

/// A loaded library.
#[derive(Debug, Clone)]
pub struct Library {
    icons: Vec<Icon>,
    by_id: BTreeMap<String, usize>,
    suggested: Vec<usize>,
    packs: usize,
}

/// `deck.icons.search`'s default `limit`.
pub const DEFAULT_LIMIT: usize = 48;
/// `deck.icons.search`'s largest `limit`.
pub const MAX_LIMIT: usize = 200;

impl Library {
    /// Parses a `library.json`. Err on another format, a duplicate id or a `suggested` id that is
    /// not an icon.
    pub fn parse(bytes: &[u8]) -> Result<Library, String> {
        let f: File = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if f.format != 1 {
            return Err(format!("library format {} (want 1)", f.format));
        }
        let mut by_id = BTreeMap::new();
        for (i, icon) in f.icons.iter().enumerate() {
            if by_id.insert(icon.id.clone(), i).is_some() {
                return Err(format!("icon {:?} is listed twice", icon.id));
            }
        }
        let suggested = f
            .suggested
            .iter()
            .map(|id| {
                by_id
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("suggested icon {id:?} is not in the library"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Library {
            icons: f.icons,
            by_id,
            suggested,
            packs: f.packs.len(),
        })
    }

    /// The embedded library (parsed once).
    pub fn embedded() -> Arc<Library> {
        static LIB: OnceLock<Arc<Library>> = OnceLock::new();
        LIB.get_or_init(|| {
            // Checked by `the_embedded_library_loads`; a broken file is a build bug.
            Arc::new(Library::parse(EMBEDDED).expect("host/assets/icons/library.json"))
        })
        .clone()
    }

    /// Every icon, in file order (sorted by id).
    pub fn icons(&self) -> &[Icon] {
        &self.icons
    }

    /// The icon `id` (`<pack>/<name>`).
    pub fn get(&self, id: &str) -> Option<&Icon> {
        self.by_id.get(id).map(|&i| &self.icons[i])
    }

    /// How many packs the file lists.
    pub fn packs(&self) -> usize {
        self.packs
    }

    /// The suggested icons' ids, in order.
    pub fn suggested(&self) -> Vec<&str> {
        self.suggested
            .iter()
            .map(|&i| self.icons[i].id.as_str())
            .collect()
    }

    /// `deck.icons.search` (ipc.md): `q` trimmed and split at whitespace; an icon matches when
    /// every word is a case-insensitive substring of its name or of one of its tags. Order: name
    /// equal to `q`, name starting with `q`, other name matches, tag matches; ties by name. An empty
    /// `q`: the suggested icons in their order, then every other icon by name.
    pub fn search(&self, q: &str, limit: usize) -> IconsSearchResult {
        let info = |i: &Icon| IconInfo {
            id: i.id.clone(),
            name: i.name.clone(),
            pack: i.pack.clone(),
        };
        let total = self.icons.len() as u64;
        let q = q.trim().to_lowercase();
        if q.is_empty() {
            let mut rest: Vec<usize> = (0..self.icons.len())
                .filter(|i| !self.suggested.contains(i))
                .collect();
            rest.sort_by(|a, b| self.icons[*a].name.cmp(&self.icons[*b].name));
            let icons = self
                .suggested
                .iter()
                .chain(&rest)
                .take(limit)
                .map(|&i| info(&self.icons[i]))
                .collect();
            return IconsSearchResult {
                icons,
                total,
                matches: total,
            };
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut hits: Vec<(u8, &Icon)> = self
            .icons
            .iter()
            .filter_map(|icon| {
                let name = icon.name.to_lowercase();
                let tags: Vec<String> = icon.tags.iter().map(|t| t.to_lowercase()).collect();
                let in_name = words.iter().all(|w| name.contains(w));
                let all = words
                    .iter()
                    .all(|w| name.contains(w) || tags.iter().any(|t| t.contains(w)));
                if !all {
                    return None;
                }
                let rank = if name == q {
                    0
                } else if name.starts_with(&q) {
                    1
                } else if in_name {
                    2
                } else {
                    3
                };
                Some((rank, icon))
            })
            .collect();
        hits.sort_by(|a, b| (a.0, &a.1.name).cmp(&(b.0, &b.1.name)));
        IconsSearchResult {
            matches: hits.len() as u64,
            icons: hits.iter().take(limit).map(|(_, i)| info(i)).collect(),
            total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn fixture(name: &str) -> Value {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/deck/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    fn test_library() -> Library {
        Library::parse(&serde_json::to_vec(&fixture("library_test.json")).unwrap()).unwrap()
    }

    /// The embedded library (`host/assets/icons/library.json`, deck-icons' real Lucide library):
    /// loads, ids unique and sorted, every `suggested` id exists. Does not assume the test fixture's
    /// tags.
    #[test]
    fn the_embedded_library_loads() {
        let lib = Library::embedded();
        assert!(lib.icons().len() > 1000, "{} icons", lib.icons().len());
        let ids: Vec<&str> = lib.icons().iter().map(|i| i.id.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids, sorted, "unique and sorted by id");
        assert!(!lib.suggested().is_empty());
        for s in lib.suggested() {
            assert!(lib.get(s).is_some(), "{s}");
        }
        assert!(lib.packs() >= 1);
        // the design's Quick Actions sample icons
        for n in [
            "folder",
            "mic-off",
            "lock",
            "square-terminal",
            "lightbulb",
            "rocket",
        ] {
            let icon = lib.get(&format!("lucide/{n}")).unwrap();
            assert!(icon.svg.contains("<svg"), "{n}");
        }
        let r = lib.search("", 5);
        assert_eq!(r.matches, r.total);
        assert_eq!(r.icons[0].id, lib.suggested()[0]);
        let r = lib.search("square terminal", 200);
        assert!(r.icons.iter().any(|i| i.id == "lucide/square-terminal"));
        assert_eq!(r.icons[0].id, "lucide/square-terminal", "the exact name first");
    }

    #[test]
    fn search_answers_the_fixtures() {
        let lib = test_library();
        for f in ["ipc_deck_icons_search.json", "ipc_deck_icons_search_empty.json"] {
            let fx = fixture(f);
            let q = fx["params"]["q"].as_str().unwrap();
            let limit = fx["params"]["limit"].as_u64().unwrap() as usize;
            assert_eq!(json!(lib.search(q, limit)), fx["result"], "{f}");
        }
    }

    #[test]
    fn search_orders_names_then_tags_and_needs_every_word() {
        let lib = test_library();
        let ids = |q: &str| -> Vec<String> {
            lib.search(q, 200)
                .icons
                .into_iter()
                .map(|i| i.id)
                .collect()
        };
        // "sound" is only a tag (volume-1, volume-2)
        assert_eq!(ids("sound"), ["lucide/volume-1", "lucide/volume-2"]);
        // a name match comes before a tag match: "light" is lightbulb's name and its tag
        assert_eq!(ids("LIGHT"), ["lucide/lightbulb"]);
        // every word must match: "volume louder" only volume-2 (louder is its tag)
        assert_eq!(ids("  volume   louder "), ["lucide/volume-2"]);
        assert!(ids("nothing-like-this").is_empty());
        // exact name first, then prefix, then contains
        assert_eq!(ids("lock")[0], "lucide/lock");
        assert_eq!(lib.search("o", 2).icons.len(), 2);
        assert!(lib.search("o", 2).matches > 2);
    }

    #[test]
    fn a_bad_library_is_refused() {
        assert!(Library::parse(br#"{"format": 2, "icons": []}"#).is_err());
        let dup = br#"{"format": 1, "icons": [
            {"id": "p/a", "name": "a", "pack": "p", "svg": "<svg/>"},
            {"id": "p/a", "name": "a", "pack": "p", "svg": "<svg/>"}]}"#;
        assert!(Library::parse(dup).is_err());
        let sug = br#"{"format": 1, "icons": [], "suggested": ["p/x"]}"#;
        assert!(Library::parse(sug).is_err());
    }
}
