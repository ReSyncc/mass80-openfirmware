//! Which stats the keyboard shows, their order and cadence (`docs/contracts/gaps1/README.md` "Rows
//! 10 and 11", service): the `[stats_layout]` config section, `stats.layout.get` / `.set`, the
//! profile section `stats` (`stats.cbor`) and its export part.
//!
//! The layout is this computer's own (no scope). It reaches the keyboard only through the profile
//! sync: the provider builds `stats.cbor` (canonical CBOR of `{"v": 1, "shown", "interval_ms"}`)
//! for any layout but the default one, for which the profile carries no file (the device then
//! uses its built-in layout, which is the default). The service's own STATS cadence stays what
//! the device asks for with SUBSCRIBE.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use m80_ipc::api::stats::{StatId, StatsLayout, INTERVALS_MS, MAX_SHOWN};
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::Value as Cbor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::features::profile::{ProfileSections, SectionContent, SectionError, SectionProvider};

/// The config section: `[stats_layout]`.
pub const SECTION: &str = "stats_layout";
/// The profile section: `stats.cbor`.
pub const SECTION_NAME: &str = "stats";
/// Size limit of `stats.cbor` (the profiles contract's allocation).
pub const MAX_BYTES: usize = 256;
/// `v` of `stats.cbor`.
pub const VERSION: u64 = 1;

/// `-32602` message for a bad `shown`.
pub const BAD_SHOWN: &str = "shown holds 1 to 4 different stats";
/// `-32602` message for a bad `interval_ms`.
pub const BAD_INTERVAL: &str = "interval_ms must be 1000, 2000 or 5000";
/// `-32602` message when neither member is given.
pub const NOTHING_GIVEN: &str = "give shown or interval_ms";

/// `[stats_layout]` as written in `config.toml` (absent: the default layout).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutSection {
    /// The stats shown, in screen order; absent: the default's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Vec<String>>,
    /// The cadence, ms; absent: the default's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u32>,
}

/// A refused value: the offending member (`data.key`) and the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// `shown` or `interval_ms`.
    pub key: &'static str,
    /// For people.
    pub message: &'static str,
}

impl Refusal {
    fn shown() -> Refusal {
        Refusal {
            key: "shown",
            message: BAD_SHOWN,
        }
    }

    fn interval() -> Refusal {
        Refusal {
            key: "interval_ms",
            message: BAD_INTERVAL,
        }
    }

    /// The `-32602` error with `data.key`.
    pub fn to_rpc(&self) -> ErrorObject {
        ErrorObject::new(code::INVALID_PARAMS, self.message).with_data(json!({ "key": self.key }))
    }
}

/// 1 to [`MAX_SHOWN`] distinct ids of [`StatId::ALL`].
pub fn check_shown<S: AsRef<str>>(ids: &[S]) -> Result<Vec<StatId>, Refusal> {
    if ids.is_empty() || ids.len() > MAX_SHOWN {
        return Err(Refusal::shown());
    }
    let mut out: Vec<StatId> = Vec::with_capacity(ids.len());
    for s in ids {
        match StatId::parse(s.as_ref()) {
            Some(id) if !out.contains(&id) => out.push(id),
            _ => return Err(Refusal::shown()),
        }
    }
    Ok(out)
}

/// One of [`INTERVALS_MS`].
pub fn check_interval(ms: u64) -> Result<u32, Refusal> {
    INTERVALS_MS
        .into_iter()
        .find(|i| u64::from(*i) == ms)
        .ok_or_else(Refusal::interval)
}

/// The members of a JSON object (`stats.layout.set` params, the profile part): `shown` and
/// `interval_ms` checked in that order; unknown members are ignored. `(None, None)` when neither
/// is given.
fn parse_members(o: &Map<String, Value>) -> Result<(Option<Vec<StatId>>, Option<u32>), Refusal> {
    let shown = match o.get("shown") {
        None => None,
        Some(Value::Array(a)) => {
            let ids: Option<Vec<&str>> = a.iter().map(Value::as_str).collect();
            Some(check_shown(&ids.ok_or_else(Refusal::shown)?)?)
        }
        Some(_) => return Err(Refusal::shown()),
    };
    let interval_ms = match o.get("interval_ms") {
        None => None,
        Some(v) => Some(check_interval(v.as_u64().ok_or_else(Refusal::interval)?)?),
    };
    Ok((shown, interval_ms))
}

/// `stats.layout.set` params against `current`: the layout after the change. At least one member;
/// absent / `null` params count as `{}` (refused as giving neither).
pub fn apply_params(current: &StatsLayout, params: Option<&Value>) -> Result<StatsLayout, ErrorObject> {
    let empty = Map::new();
    let o = match params {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(o)) => o,
        Some(_) => {
            return Err(ErrorObject::new(
                code::INVALID_PARAMS,
                "params must be an object",
            ))
        }
    };
    let (shown, interval_ms) = parse_members(o).map_err(|r| r.to_rpc())?;
    if shown.is_none() && interval_ms.is_none() {
        return Err(ErrorObject::new(code::INVALID_PARAMS, NOTHING_GIVEN)
            .with_data(json!({ "key": "shown" })));
    }
    Ok(StatsLayout {
        shown: shown.unwrap_or_else(|| current.shown.clone()),
        interval_ms: interval_ms.unwrap_or(current.interval_ms),
    })
}

/// The profile part `stats` (`{"shown", "interval_ms"}`, as `stats.layout.set` checks it): the
/// layout it describes. A member it lacks is the default layout's (a part is a whole layout).
pub fn parse_part(part: &Value) -> Result<StatsLayout, String> {
    let o = part
        .as_object()
        .ok_or("the stats part is not a JSON object")?;
    let bad = |r: Refusal| format!("stats part: {}", r.message);
    let (shown, interval_ms) = parse_members(o).map_err(bad)?;
    if shown.is_none() && interval_ms.is_none() {
        return Err(format!("stats part: {NOTHING_GIVEN}"));
    }
    let d = StatsLayout::default();
    Ok(StatsLayout {
        shown: shown.unwrap_or(d.shown),
        interval_ms: interval_ms.unwrap_or(d.interval_ms),
    })
}

/// The profile part of `layout` (what `profile.export` writes for it).
pub fn part_of(layout: &StatsLayout) -> Value {
    json!({
        "shown": layout.shown.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        "interval_ms": layout.interval_ms,
    })
}

/// Validator of `[stats_layout]` ([`crate::feature::ConfigSection`]).
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    from_section(v).map(drop)
}

/// The layout a `[stats_layout]` value describes (a member it lacks is the default's).
pub fn from_section(v: &toml::Value) -> Result<StatsLayout, String> {
    let s: LayoutSection = v.clone().try_into().map_err(|e| e.to_string())?;
    let d = StatsLayout::default();
    let shown = match &s.shown {
        None => d.shown,
        Some(ids) => check_shown(ids).map_err(|r| r.message.to_string())?,
    };
    let interval_ms = match s.interval_ms {
        None => d.interval_ms,
        Some(ms) => check_interval(u64::from(ms)).map_err(|r| r.message.to_string())?,
    };
    Ok(StatsLayout { shown, interval_ms })
}

/// `[stats_layout]` for `layout`; None (no section) for the default layout.
pub fn to_section(layout: &StatsLayout) -> Option<LayoutSection> {
    (*layout != StatsLayout::default()).then(|| LayoutSection {
        shown: Some(layout.shown.iter().map(|s| s.as_str().to_owned()).collect()),
        interval_ms: Some(layout.interval_ms),
    })
}

/// The canonical CBOR of `stats.cbor` for `layout`: `{"v": 1, "shown": [text], "interval_ms":
/// uint}` (`fixtures/stats_section_example.json` for that layout).
pub fn section_bytes(layout: &StatsLayout) -> Vec<u8> {
    Cbor::Map(vec![
        (Cbor::text("v"), Cbor::Integer(i128::from(VERSION))),
        (
            Cbor::text("shown"),
            Cbor::Array(layout.shown.iter().map(|s| Cbor::text(s.as_str())).collect()),
        ),
        (
            Cbor::text("interval_ms"),
            Cbor::Integer(i128::from(layout.interval_ms)),
        ),
    ])
    .to_canonical()
}

/// The section for `layout`: None for the default layout (no `stats.cbor`).
pub fn section_for(layout: &StatsLayout) -> Option<Vec<u8>> {
    (*layout != StatsLayout::default()).then(|| section_bytes(layout))
}

/// Why [`Layouts::set`] changed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetError {
    /// The configuration file could not be written.
    Save(String),
}

/// The layout in force, persisted in `[stats_layout]`, and the profile section it makes.
#[derive(Debug)]
pub struct Layouts {
    layout: Mutex<StatsLayout>,
    /// Serialises changes (a `set` and an import never interleave their write and update).
    write: Mutex<()>,
    /// The config file (set at start; until then changes are kept in memory only).
    config_path: OnceLock<PathBuf>,
    /// The profile feature's registry (set at start when there is one).
    sections: OnceLock<Arc<ProfileSections>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Layouts {
    /// `layout` in force, kept in memory until [`set_config_path`](Self::set_config_path).
    pub fn new(layout: StatsLayout) -> Layouts {
        Layouts {
            layout: Mutex::new(layout),
            write: Mutex::new(()),
            config_path: OnceLock::new(),
            sections: OnceLock::new(),
        }
    }

    /// The layout the loaded configuration holds (`[stats_layout]`; the default when absent, or
    /// unreadable, which config validation refuses before a service starts).
    pub fn from_config(cfg: &crate::config::Config) -> Layouts {
        let layout = match cfg.features.get(SECTION) {
            None => StatsLayout::default(),
            Some(v) => from_section(v).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "[stats_layout]: using the default layout");
                StatsLayout::default()
            }),
        };
        Layouts::new(layout)
    }

    /// Where changes are persisted (once, at start).
    pub fn set_config_path(&self, p: PathBuf) {
        let _ = self.config_path.set(p);
    }

    /// The profile feature's registry to tell about changes (once, at start).
    pub fn set_sections(&self, s: Arc<ProfileSections>) {
        let _ = self.sections.set(s);
    }

    /// The layout in force (`stats.layout.get`).
    pub fn get(&self) -> StatsLayout {
        lock(&self.layout).clone()
    }

    /// Makes `new` the layout: persists it (`[stats_layout]`, removed for the default layout), then
    /// keeps it and calls `changed("stats")` when the section's content changed. Nothing changes
    /// when the file cannot be written. An identical layout writes nothing and calls nothing.
    pub fn set(&self, new: StatsLayout) -> Result<StatsLayout, SetError> {
        let _w = lock(&self.write);
        let old = self.get();
        if new == old {
            return Ok(old);
        }
        if let Some(path) = self.config_path.get() {
            write_section(path, &new).map_err(SetError::Save)?;
        }
        *lock(&self.layout) = new.clone();
        if section_for(&new) != section_for(&old) {
            if let Some(s) = self.sections.get() {
                s.changed(SECTION_NAME);
            }
        }
        tracing::info!(shown = ?new.shown, interval_ms = new.interval_ms, "stats layout changed");
        Ok(new)
    }
}

/// Writes `[stats_layout]` for `layout` (removes it for the default layout) through the service's
/// one config writer, keeping every other section.
fn write_section(path: &Path, layout: &StatsLayout) -> Result<(), String> {
    crate::config::edit_section(path, SECTION, |_| Ok(to_section(layout))).map(drop)
}

/// The `stats` section provider (registered with the profile feature at start).
#[derive(Debug)]
pub struct StatsSectionProvider(pub Arc<Layouts>);

impl SectionProvider for StatsSectionProvider {
    fn name(&self) -> &'static str {
        SECTION_NAME
    }

    fn max_bytes(&self) -> usize {
        MAX_BYTES
    }

    /// `stats.cbor` of the layout in force; `Ok(None)` (no file) for the default layout.
    fn build(&self) -> Result<Option<SectionContent>, SectionError> {
        Ok(section_for(&self.0.get()).map(|bytes| SectionContent {
            bytes,
            assets: vec![],
        }))
    }

    /// The part `{"shown", "interval_ms"}`; none for the default layout.
    fn export(&self) -> Result<Option<Value>, SectionError> {
        let l = self.0.get();
        Ok((l != StatsLayout::default()).then(|| part_of(&l)))
    }

    fn check_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        match part {
            None => Ok(()),
            Some(p) => parse_part(p).map(drop).map_err(SectionError),
        }
    }

    /// Sets the part's layout; an archive without the part resets to the default layout.
    fn apply_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        let layout = match part {
            None => StatsLayout::default(),
            Some(p) => parse_part(p).map_err(SectionError)?,
        };
        self.0
            .set(layout)
            .map(drop)
            .map_err(|SetError::Save(e)| SectionError(format!("the configuration could not be written: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn layout(shown: &[StatId], interval_ms: u32) -> StatsLayout {
        StatsLayout {
            shown: shown.to_vec(),
            interval_ms,
        }
    }

    fn example() -> StatsLayout {
        layout(
            &[StatId::Mem, StatId::Cpu, StatId::Net, StatId::GpuTemp],
            2000,
        )
    }

    fn key_of(e: &ErrorObject) -> String {
        assert_eq!(e.code, code::INVALID_PARAMS, "{e:?}");
        e.data.as_ref().unwrap()["key"].as_str().unwrap().to_owned()
    }

    #[test]
    fn params_are_checked_shown_first_and_merged_with_the_current_layout() {
        let cur = StatsLayout::default();
        let l = apply_params(&cur, Some(&json!({"interval_ms": 5000}))).unwrap();
        assert_eq!(l, layout(&cur.shown, 5000));
        let l = apply_params(&cur, Some(&json!({"shown": ["gpu_mem"], "zzz": 1}))).unwrap();
        assert_eq!(l, layout(&[StatId::GpuMem], 1000), "unknown members are ignored");
        for (p, key) in [
            (json!({}), "shown"),
            (json!({"zzz": 1}), "shown"),
            (json!({"shown": []}), "shown"),
            (json!({"shown": ["cpu", "gpu", "mem", "net", "cpu_temp"]}), "shown"),
            (json!({"shown": ["cpu", "cpu"]}), "shown"),
            (json!({"shown": ["fan"]}), "shown"),
            (json!({"shown": "cpu"}), "shown"),
            (json!({"shown": null}), "shown"),
            (json!({"shown": [1]}), "shown"),
            (json!({"shown": ["fan"], "interval_ms": 1500}), "shown"),
            (json!({"interval_ms": 1500}), "interval_ms"),
            (json!({"interval_ms": 0}), "interval_ms"),
            (json!({"interval_ms": -1000}), "interval_ms"),
            (json!({"interval_ms": 2000.5}), "interval_ms"),
            (json!({"interval_ms": "2000"}), "interval_ms"),
            (json!({"interval_ms": null}), "interval_ms"),
            (json!({"shown": ["cpu"], "interval_ms": 1500}), "interval_ms"),
        ] {
            let e = apply_params(&cur, Some(&p)).unwrap_err();
            assert_eq!(key_of(&e), key, "{p}");
        }
        assert_eq!(key_of(&apply_params(&cur, None).unwrap_err()), "shown");
        let e = apply_params(&cur, Some(&json!([1]))).unwrap_err();
        assert_eq!(e.code, code::INVALID_PARAMS);
        let e = apply_params(&cur, Some(&json!({"shown": ["cpu", "cpu"]}))).unwrap_err();
        assert_eq!(e.message, BAD_SHOWN);
        let e = apply_params(&cur, Some(&json!({"interval_ms": 1}))).unwrap_err();
        assert_eq!(e.message, BAD_INTERVAL);
    }

    #[test]
    fn section_bytes_are_canonical_and_absent_for_the_default() {
        assert_eq!(
            m80_proto::to_hex(&section_bytes(&example())),
            "a36176016573686f776e84636d656d63637075636e6574686770755f74656d706b696e74657276616c5f6d731907d0"
        );
        assert_eq!(section_for(&StatsLayout::default()), None);
        // the longest ids fit the allocation with room to spare
        let big = layout(&StatId::ALL[3..], 5000);
        assert!(section_bytes(&big).len() < MAX_BYTES / 2);
    }

    #[test]
    fn the_config_section_round_trips_and_validates() {
        let cfg = Config::parse(
            "[stats_layout]\nshown = [\"mem\", \"cpu\", \"net\", \"gpu_temp\"]\ninterval_ms = 2000\n",
            "test",
        )
        .unwrap();
        cfg.validate().unwrap();
        assert_eq!(Layouts::from_config(&cfg).get(), example());
        assert_eq!(Layouts::from_config(&Config::default()).get(), StatsLayout::default());
        let only = Config::parse("[stats_layout]\ninterval_ms = 5000\n", "t").unwrap();
        assert_eq!(Layouts::from_config(&only).get(), layout(&StatsLayout::default().shown, 5000));
        for bad in [
            "[stats_layout]\nshown = []\n",
            "[stats_layout]\nshown = [\"fan\"]\n",
            "[stats_layout]\nshown = [\"cpu\", \"cpu\"]\n",
            "[stats_layout]\ninterval_ms = 1500\n",
            "[stats_layout]\nzzz = 1\n",
        ] {
            let e = Config::parse(bad, "t").unwrap_err().to_string();
            assert!(e.contains("[stats_layout]"), "{bad}: {e}");
        }
        assert_eq!(to_section(&StatsLayout::default()), None);
        let s = to_section(&example()).unwrap();
        let v = toml::Value::try_from(&s).unwrap();
        assert_eq!(from_section(&v).unwrap(), example());
    }

    #[test]
    fn parts_are_whole_layouts() {
        assert_eq!(parse_part(&part_of(&example())).unwrap(), example());
        assert_eq!(
            parse_part(&json!({"interval_ms": 2000})).unwrap(),
            layout(&StatsLayout::default().shown, 2000)
        );
        for bad in [json!([]), json!({}), json!({"shown": ["fan"]}), json!({"interval_ms": 3})] {
            assert!(parse_part(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn set_counts_changes_writes_the_file_and_changes_nothing_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[link]\nhost_name = \"x\"\n").unwrap();
        let l = Layouts::new(StatsLayout::default());
        let reg = Arc::new(ProfileSections::default());
        l.set_config_path(path.clone());
        l.set_sections(reg.clone());
        assert_eq!(l.set(StatsLayout::default()).unwrap(), StatsLayout::default());
        assert_eq!(reg.changed_count(SECTION_NAME), 0, "identical: nothing");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[link]\nhost_name = \"x\"\n");
        l.set(example()).unwrap();
        assert_eq!(reg.changed_count(SECTION_NAME), 1);
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.link.host_name, "x", "other sections kept");
        assert_eq!(Layouts::from_config(&cfg).get(), example());
        l.set(example()).unwrap();
        assert_eq!(reg.changed_count(SECTION_NAME), 1);
        l.set(StatsLayout::default()).unwrap();
        assert_eq!(reg.changed_count(SECTION_NAME), 2);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("stats_layout"));
        // a file that is not valid TOML cannot be rewritten: nothing changes
        std::fs::write(&path, "not toml [").unwrap();
        assert!(matches!(l.set(example()), Err(SetError::Save(_))));
        assert_eq!(l.get(), StatsLayout::default());
        assert_eq!(reg.changed_count(SECTION_NAME), 2);
    }

    #[test]
    fn the_provider_builds_exports_and_imports() {
        let l = Arc::new(Layouts::new(StatsLayout::default()));
        let p = StatsSectionProvider(l.clone());
        assert_eq!((p.name(), p.max_bytes()), ("stats", 256));
        assert_eq!(p.build().unwrap(), None);
        assert_eq!(p.export().unwrap(), None);
        p.check_import(Some(&part_of(&example()))).unwrap();
        assert!(p.check_import(Some(&json!({"shown": []}))).is_err());
        assert_eq!(l.get(), StatsLayout::default(), "check changes nothing");
        p.apply_import(Some(&part_of(&example()))).unwrap();
        assert_eq!(l.get(), example());
        let c = p.build().unwrap().unwrap();
        assert_eq!(c.bytes, section_bytes(&example()));
        assert!(c.assets.is_empty());
        assert_eq!(p.export().unwrap(), Some(part_of(&example())));
        p.apply_import(None).unwrap();
        assert_eq!(l.get(), StatsLayout::default());
    }
}
