//! The `[power]` config section: the policy slots, the active scope and the idle source, and how
//! `power.set_policy` persists them.
//!
//! ```toml
//! [power]
//! idle_source = "system"       # "system" (the platform's IdleSource) | "none" (no USER_STATE:
//!                              # the device runs on its own timers)
//! scope = "global"             # active slot: "global" | "this_computer"
//!
//! [power.global]               # the global policy (absent keys: built-in defaults)
//! dim_after_s = 120
//! off_after_s = 300
//! dim_level = 15
//! on_lock = "off"
//! wake_on_touch = true
//! touch_awake_s = 30
//! always_on_clock = false
//! pixel_shift = true
//! static_limit_s = 600
//! brightness = 55              # 0-100; absent: this slot sets no brightness (the keyboard
//!                              # keeps its own level)
//!
//! [power.computers.<host_id>]  # "this computer"'s policy, keyed by this install's
//! dim_after_s = 60             # link.host_id ("local" when there is none); absent: a copy of
//!                              # the global policy (brightness included)
//! ```
//!
//! `power.set_policy` rewrites only the `[power]` tables of the file (comments inside them are
//! not kept; everything else is) and checks that the result parses back to the same
//! configuration before replacing the file atomically. Setting `brightness` to null removes the
//! key (`docs/contracts/gaps1/` "Row 6").

use std::collections::BTreeMap;
use std::path::Path;

use m80_ipc::api::power::{OnLock as IpcOnLock, PartialPolicy, Policy as IpcPolicy, Scope};
use m80_proto::chan::power::{OnLock, Policy, PolicyPatch, BRIGHTNESS_MAX, POLICY_KEYS};
use serde::{Deserialize, Serialize};
use serde_json::Value;


/// Where USER_STATE comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleSourceKind {
    /// The platform's source (macOS, Windows); none elsewhere.
    #[default]
    System,
    /// None: no USER_STATE is sent and the device follows its own timers.
    None,
}

/// `[power]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PowerSection {
    /// Idle source.
    pub idle_source: IdleSourceKind,
    /// Active policy slot.
    pub scope: Scope,
    /// `[power.global]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global: Option<PartialPolicy>,
    /// `[power.computers.<host_id>]`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub computers: BTreeMap<String, PartialPolicy>,
}

/// Validator for [`crate::feature::ConfigSection`].
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: PowerSection = v.clone().try_into().map_err(|e| e.to_string())?;
    if let Some(g) = &s.global {
        patch_of(g)
            .apply(&Policy::default())
            .map_err(|k| format!("global.{k} out of range"))?;
    }
    for (id, p) in &s.computers {
        patch_of(p)
            .apply(&Policy::default())
            .map_err(|k| format!("computers.{id}.{k} out of range"))?;
    }
    Ok(())
}

fn on_lock_to_ipc(o: OnLock) -> IpcOnLock {
    match o {
        OnLock::Off => IpcOnLock::Off,
        OnLock::Dim => IpcOnLock::Dim,
        OnLock::Stay => IpcOnLock::Stay,
    }
}

fn on_lock_from_ipc(o: IpcOnLock) -> OnLock {
    match o {
        IpcOnLock::Off => OnLock::Off,
        IpcOnLock::Dim => OnLock::Dim,
        IpcOnLock::Stay => OnLock::Stay,
    }
}

/// The wire policy as the IPC type.
pub fn to_ipc(p: &Policy) -> IpcPolicy {
    IpcPolicy {
        dim_after_s: p.dim_after_s,
        off_after_s: p.off_after_s,
        dim_level: p.dim_level,
        on_lock: on_lock_to_ipc(p.on_lock),
        wake_on_touch: p.wake_on_touch,
        touch_awake_s: p.touch_awake_s,
        always_on_clock: p.always_on_clock,
        pixel_shift: p.pixel_shift,
        static_limit_s: p.static_limit_s,
        brightness: p.brightness,
    }
}

/// A full policy as a stored (partial) one (no `brightness` key while it has none).
pub fn to_partial(p: &Policy) -> PartialPolicy {
    PartialPolicy {
        dim_after_s: Some(p.dim_after_s),
        off_after_s: Some(p.off_after_s),
        dim_level: Some(p.dim_level),
        on_lock: Some(on_lock_to_ipc(p.on_lock)),
        wake_on_touch: Some(p.wake_on_touch),
        touch_awake_s: Some(p.touch_awake_s),
        always_on_clock: Some(p.always_on_clock),
        pixel_shift: Some(p.pixel_shift),
        static_limit_s: Some(p.static_limit_s),
        brightness: p.brightness,
    }
}

/// A stored (partial) policy as a patch.
pub fn patch_of(p: &PartialPolicy) -> PolicyPatch {
    PolicyPatch {
        dim_after_s: p.dim_after_s,
        off_after_s: p.off_after_s,
        dim_level: p.dim_level,
        on_lock: p.on_lock.map(on_lock_from_ipc),
        wake_on_touch: p.wake_on_touch,
        touch_awake_s: p.touch_awake_s,
        always_on_clock: p.always_on_clock,
        pixel_shift: p.pixel_shift,
        static_limit_s: p.static_limit_s,
        brightness: p.brightness,
    }
}

/// Parses a JSON partial policy against `base`: all-or-nothing; `Err(key)` names the first
/// offending key in the channel's key order (wrong type, out of range, `off_after_s` below
/// `dim_after_s`; `brightness` last), then the first unknown key. `brightness`: an integer 0–100,
/// or null for none (absent: the base's).
pub fn parse_partial(
    v: &serde_json::Map<String, Value>,
    base: &Policy,
) -> Result<Policy, String> {
    let mut patch = PolicyPatch::default();
    // Some(None): null, the slot sets no brightness again.
    let mut brightness: Option<Option<u32>> = None;
    for &key in POLICY_KEYS {
        let Some(val) = v.get(key) else {
            if key == "off_after_s" {
                let dim = patch.dim_after_s.unwrap_or(base.dim_after_s);
                if base.off_after_s < dim {
                    return Err(key.into());
                }
            }
            continue;
        };
        let bad = || key.to_string();
        if key == "brightness" {
            brightness = Some(match val {
                Value::Null => None,
                n => Some(
                    n.as_u64()
                        .filter(|n| *n <= u64::from(BRIGHTNESS_MAX))
                        .ok_or_else(bad)? as u32,
                ),
            });
        } else if let Some(r) = m80_proto::chan::power::range(key) {
            let n = val
                .as_u64()
                .filter(|n| (u64::from(r.min)..=u64::from(r.max)).contains(n))
                .ok_or_else(bad)? as u32;
            match key {
                "dim_after_s" => patch.dim_after_s = Some(n),
                "off_after_s" => {
                    if n < patch.dim_after_s.unwrap_or(base.dim_after_s) {
                        return Err(bad());
                    }
                    patch.off_after_s = Some(n)
                }
                "dim_level" => patch.dim_level = Some(n),
                "touch_awake_s" => patch.touch_awake_s = Some(n),
                _ => patch.static_limit_s = Some(n),
            }
        } else if key == "on_lock" {
            let o = val.as_str().and_then(OnLock::parse).ok_or_else(bad)?;
            patch.on_lock = Some(o);
        } else {
            let b = val.as_bool().ok_or_else(bad)?;
            match key {
                "wake_on_touch" => patch.wake_on_touch = Some(b),
                "always_on_clock" => patch.always_on_clock = Some(b),
                _ => patch.pixel_shift = Some(b),
            }
        }
    }
    if let Some(unknown) = v.keys().find(|k| !POLICY_KEYS.contains(&k.as_str())) {
        return Err(unknown.clone());
    }
    let mut p = patch.apply(base).map_err(str::to_string)?;
    if let Some(b) = brightness {
        p.brightness = b;
    }
    Ok(p)
}

/// The policy slots and the active scope (in memory).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    /// Active scope.
    pub scope: Scope,
    /// Global slot.
    pub global: Policy,
    /// This computer's slot (None: not set yet, follows the global one).
    pub this_computer: Option<Policy>,
    /// Key of this computer in `[power.computers]`.
    pub host_key: String,
    /// The section as loaded (other computers' entries are kept when writing).
    pub section: PowerSection,
}

impl Store {
    /// The store described by a config section. Invalid stored values (already rejected by
    /// [`validate_section`] at load) fall back to the defaults.
    pub fn from_section(section: PowerSection, host_key: String) -> Store {
        let resolve = |p: &PartialPolicy| patch_of(p).apply(&Policy::default()).ok();
        let global = section
            .global
            .as_ref()
            .and_then(resolve)
            .unwrap_or_default();
        let this_computer = section.computers.get(&host_key).and_then(resolve);
        Store {
            scope: section.scope,
            global,
            this_computer,
            host_key,
            section,
        }
    }

    /// A slot's policy.
    pub fn slot(&self, scope: Scope) -> Policy {
        match scope {
            Scope::Global => self.global.clone(),
            Scope::ThisComputer => self.this_computer.clone().unwrap_or_else(|| self.global.clone()),
        }
    }

    /// The policy in effect.
    pub fn effective(&self) -> Policy {
        self.slot(self.scope)
    }

    /// This store with `scope` active and its slot set to `policy`.
    pub fn with(&self, scope: Scope, policy: Policy) -> Store {
        let mut s = self.with_slot(scope, policy);
        s.scope = scope;
        s.section.scope = scope;
        s
    }

    /// This store with `slot` set to `policy` and the active scope as it is (gaps1 "Row 7").
    pub fn with_slot(&self, slot: Scope, policy: Policy) -> Store {
        let mut s = self.clone();
        match slot {
            Scope::Global => s.global = policy,
            Scope::ThisComputer => s.this_computer = Some(policy),
        }
        s.section.scope = s.scope;
        s.section.global = Some(to_partial(&s.global));
        if let Some(p) = &s.this_computer {
            s.section
                .computers
                .insert(s.host_key.clone(), to_partial(p));
        }
        s
    }
}

/// Error from [`write_section`].
pub type WriteError = String;

/// Writes `section` as the `[power]` tables of the config file at `path` (created if missing)
/// through the service's one config writer ([`crate::config::edit_section`]: under its lock,
/// from the file as it is now, so a concurrent write of another feature's section is kept),
/// keeping the rest; refuses (file unchanged) unless the result parses back to the old
/// configuration with the new section. Returns the previous `[power]` value (`None`: there was
/// none) for [`restore`].
pub fn write_section(
    path: &Path,
    section: &PowerSection,
) -> Result<Option<toml::Value>, WriteError> {
    crate::config::edit_section(path, "power", |_| Ok(Some(section)))
}

/// Puts back the `[power]` value [`write_section`] replaced (best effort), the same way: other
/// sections, including any written in the meantime, stay as they are.
pub fn restore(path: &Path, previous: Option<toml::Value>) {
    if let Err(e) = crate::config::edit_section(path, "power", |_| Ok(previous)) {
        tracing::warn!(path = %path.display(), error = %e, "could not restore [power] in the config file");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use serde_json::json;

    fn obj(v: Value) -> serde_json::Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn parse_partial_is_all_or_nothing_and_names_the_first_bad_key() {
        let base = Policy::default();
        let p = parse_partial(&obj(json!({"dim_after_s": 60, "on_lock": "dim"})), &base).unwrap();
        assert_eq!((p.dim_after_s, p.on_lock, p.off_after_s), (60, OnLock::Dim, 300));
        for (v, key) in [
            (json!({"dim_after_s": 4}), "dim_after_s"),
            (json!({"dim_after_s": 60.5}), "dim_after_s"),
            (json!({"dim_after_s": "60"}), "dim_after_s"),
            (json!({"static_limit_s": 1, "dim_level": 0}), "dim_level"),
            (json!({"off_after_s": 100}), "off_after_s"),
            (json!({"dim_after_s": 400}), "off_after_s"),
            (json!({"dim_after_s": 400, "off_after_s": 400}), "ok"),
            (json!({"on_lock": "never"}), "on_lock"),
            (json!({"wake_on_touch": 1}), "wake_on_touch"),
            (json!({"pixel_shift": null}), "pixel_shift"),
            (json!({"touch_awake_s": 3601}), "touch_awake_s"),
            (json!({"dim_level": -1}), "dim_level"),
            (json!({"zzz": 1, "dim_level": 5}), "zzz"),
            (json!({"zzz": 1, "dim_level": 500}), "dim_level"),
        ] {
            let r = parse_partial(&obj(v.clone()), &base);
            if key == "ok" {
                assert!(r.is_ok(), "{v}");
            } else {
                assert_eq!(r.unwrap_err(), key, "{v}");
            }
        }
    }

    #[test]
    fn brightness_is_0_to_100_or_null_and_checked_last() {
        let base = Policy::default();
        let set = |v: Value, base: &Policy| parse_partial(&obj(v), base);
        assert_eq!(set(json!({"brightness": 55}), &base).unwrap().brightness, Some(55));
        assert_eq!(set(json!({"brightness": 0}), &base).unwrap().brightness, Some(0));
        assert_eq!(set(json!({"brightness": 100}), &base).unwrap().brightness, Some(100));
        let lit = Policy {
            brightness: Some(70),
            ..Policy::default()
        };
        // absent: the slot's; null: none again
        assert_eq!(set(json!({"dim_level": 5}), &lit).unwrap().brightness, Some(70));
        assert_eq!(set(json!({"brightness": null}), &lit).unwrap().brightness, None);
        // a full policy read from power.get is valid input (brightness null included)
        let full = serde_json::to_value(to_ipc(&base)).unwrap();
        assert_eq!(full["brightness"], Value::Null);
        assert_eq!(set(full, &lit).unwrap(), base);
        for (v, key) in [
            (json!({"brightness": 101}), "brightness"),
            (json!({"brightness": -1}), "brightness"),
            (json!({"brightness": 55.5}), "brightness"),
            (json!({"brightness": "55"}), "brightness"),
            (json!({"brightness": true}), "brightness"),
            // after static_limit_s, before unknown keys
            (json!({"brightness": 101, "static_limit_s": 1}), "static_limit_s"),
            (json!({"brightness": 101, "zzz": 1}), "brightness"),
        ] {
            assert_eq!(set(v.clone(), &base).unwrap_err(), key, "{v}");
        }
    }

    #[test]
    fn brightness_in_the_config_file() {
        // absent = null; a value is kept per slot; the "this computer" slot copies it
        let s = Store::from_section(PowerSection::default(), "abc".into());
        assert_eq!(s.effective().brightness, None);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        std::fs::write(&p, "[power.global]\nbrightness = 55\n").unwrap();
        let load = |p: &Path| {
            Store::from_section(Config::load(p).unwrap().section("power").unwrap(), "abc".into())
        };
        let s = load(&p);
        assert_eq!(
            (s.global.brightness, s.slot(Scope::ThisComputer).brightness),
            (Some(55), Some(55))
        );
        // null removes the key
        let cleared = s.with(
            Scope::Global,
            Policy {
                brightness: None,
                ..s.global.clone()
            },
        );
        write_section(&p, &cleared.section).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("brightness"), "{text}");
        let back = load(&p);
        assert_eq!(back.global.brightness, None);
        let lit = back.with(
            Scope::ThisComputer,
            Policy {
                brightness: Some(30),
                ..back.global.clone()
            },
        );
        write_section(&p, &lit.section).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("brightness = 30"), "{text}");
        assert_eq!(load(&p).effective().brightness, Some(30));
        // out of range in the file: refused at load like any other key
        let bad: toml::Value = toml::from_str("[global]\nbrightness = 101\n").unwrap();
        assert!(validate_section(&bad).unwrap_err().contains("brightness"));
        let bad: toml::Value = toml::from_str("[computers.abc]\nbrightness = -1\n").unwrap();
        assert!(validate_section(&bad).is_err());
    }

    #[test]
    fn with_slot_writes_a_slot_without_switching_the_scope() {
        let s = Store::from_section(PowerSection::default(), "abc".into());
        let mine = Policy {
            dim_after_s: 10,
            off_after_s: 20,
            ..Policy::default()
        };
        // the inactive "this computer" slot: written, the scope stays global
        let s2 = s.with_slot(Scope::ThisComputer, mine.clone());
        assert_eq!((s2.scope, s2.section.scope), (Scope::Global, Scope::Global));
        assert_eq!(s2.effective(), Policy::default());
        assert_eq!(s2.slot(Scope::ThisComputer), mine);
        assert!(s2.section.computers.contains_key("abc"));
        // with this computer active, writing the global slot leaves the scope and the effect
        let s3 = s2.with(Scope::ThisComputer, mine.clone());
        let g = Policy {
            dim_level: 50,
            ..Policy::default()
        };
        let s4 = s3.with_slot(Scope::Global, g.clone());
        assert_eq!((s4.scope, s4.effective()), (Scope::ThisComputer, mine));
        assert_eq!(s4.slot(Scope::Global), g);
        let back = Store::from_section(s4.section.clone(), "abc".into());
        assert_eq!(
            (back.scope, back.global, back.this_computer),
            (s4.scope, s4.global, s4.this_computer)
        );
    }

    #[test]
    fn slots_and_scope() {
        let s = Store::from_section(PowerSection::default(), "abc".into());
        assert_eq!(s.effective(), Policy::default());
        assert_eq!(s.slot(Scope::ThisComputer), Policy::default());
        let mine = Policy {
            dim_after_s: 10,
            off_after_s: 20,
            ..Policy::default()
        };
        let s2 = s.with(Scope::ThisComputer, mine.clone());
        assert_eq!(s2.effective(), mine);
        assert_eq!(s2.slot(Scope::Global), Policy::default());
        assert_eq!(s2.section.scope, Scope::ThisComputer);
        assert!(s2.section.computers.contains_key("abc"));
        // round trip through the section
        let s3 = Store::from_section(s2.section.clone(), "abc".into());
        assert_eq!((s3.scope, s3.effective()), (Scope::ThisComputer, mine));
        // another computer does not see it
        let other = Store::from_section(s2.section.clone(), "def".into());
        assert_eq!(other.slot(Scope::ThisComputer), Policy::default());
    }

    #[test]
    fn section_validation() {
        let ok: toml::Value = toml::from_str("scope = \"this_computer\"\n[global]\ndim_level = 5\n").unwrap();
        assert!(validate_section(&ok).is_ok());
        let bad: toml::Value = toml::from_str("[global]\ndim_level = 500\n").unwrap();
        assert!(validate_section(&bad).unwrap_err().contains("dim_level"));
        let typo: toml::Value = toml::from_str("scop = \"global\"\n").unwrap();
        assert!(validate_section(&typo).is_err());
        let src: toml::Value = toml::from_str("idle_source = \"none\"\n").unwrap();
        assert!(validate_section(&src).is_ok());
    }

    #[test]
    fn rewriting_keeps_the_rest_of_the_file() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        let text = "# mine\n[link]\nendpoint = \"tcp://127.0.0.1:1\" # emulator\n\n[power]\nscope = \"global\"\n[power.global]\ndim_level = 7\n\n[time]\nsync_interval_secs = 600\n";
        std::fs::write(&p, text).unwrap();
        let s = Store::from_section(
            Config::load(&p).unwrap().section("power").unwrap(),
            "abc".into(),
        );
        assert_eq!(s.global.dim_level, 7);
        let s2 = s.with(Scope::ThisComputer, Policy::default());
        write_section(&p, &s2.section).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.starts_with("# mine\n[link]\n"), "{written}");
        assert!(written.contains("# emulator") && written.contains("sync_interval_secs = 600"));
        let c = Config::load(&p).unwrap();
        let back: PowerSection = c.section("power").unwrap();
        assert_eq!(back, s2.section);
        assert_eq!(c.time.sync_interval_secs, 600);
        // restore puts the old [power] back (and only that: the rest of the file stays)
        let before = Config::load(&p).unwrap();
        let prev = write_section(&p, &Store::from_section(PowerSection::default(), "x".into()).section)
            .unwrap();
        assert_eq!(prev, Some(toml::Value::try_from(&s2.section).unwrap()));
        restore(&p, prev);
        assert_eq!(Config::load(&p).unwrap(), before);
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.starts_with("# mine\n[link]\n") && written.contains("# emulator"), "{written}");
        // missing file and directory: created (and removed again by restore)
        let p2 = t.path().join("sub/config.toml");
        assert_eq!(write_section(&p2, &s2.section).unwrap(), None);
        assert_eq!(
            Config::load(&p2).unwrap().section::<PowerSection>("power").unwrap(),
            s2.section
        );
        // a dotted key we cannot rewrite: refused, file unchanged
        let p3 = t.path().join("dotted.toml");
        let odd = "power = { scope = \"global\" }\n";
        std::fs::write(&p3, odd).unwrap();
        assert!(write_section(&p3, &s2.section).is_err());
        assert_eq!(std::fs::read_to_string(&p3).unwrap(), odd);
    }
}
