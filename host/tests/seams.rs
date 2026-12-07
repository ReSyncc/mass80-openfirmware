//! The wave-2 seams with the real features on both sides (integration). Each feature's own tests use
//! fakes for the other side of a seam (`profile.rs`: fake section providers; `settings_device.rs`:
//! fake handlers; `theme.rs` / `power_contact.rs`: call the provider or handler directly); here:
//!
//! * the **real theme** section provider driven by the **real profile** feature, against m80-sim's
//!   channel 7: built once after registration, rebuilt 200 ms after `changed` (never sooner), the
//!   rev changing exactly when the section bytes do, and the theme part going through
//!   `profile.export` / `profile.import` (theme-host's `apply_import` calls `changed("theme")` from
//!   inside the profile feature's call: the re-entry must work);
//! * the **real settings_device** feature dispatching CHANGED (`Sim::request_raw(0, 8, ...)`) to the
//!   **real** `theme` and `power.override` handlers;
//! * the notes the features left for each other (see `docs/contracts/README.md` "Seams between lanes").

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::{Harness, Private};
use m80_ipc::api::profile::Profile;
use m80_link::LinkError;
use m80_proto::chan::profile::method as pm;
use m80_proto::{Frame, Kind, Value as V};
use m80_sim::chan::power::{self as simpower, ActiveOverride, PowerState};
use m80_sim::chan::profile as simprofile;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::convert::json_to_cbor;
use m80d::features::power::PowerFeature;
use m80d::features::profile::{sections, ProfileFeature};
use m80d::features::settings_device::device_settings;
use m80d::features::theme::ThemeFeature;
use m80d::stats::SyntheticSource;
use m80d::{ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::time::{sleep, timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;
const MS: fn(u64) -> Duration = Duration::from_millis;
const WORK: &str = "000102030405060708090a0b0c0d0e0f";
const CHANGED: u16 = 8;

// ---------------------------------------------------------------------------------------------
// harness: every feature real, m80-sim with channel 6 and 7

struct T {
    t: Harness,
    cfg: TempDir,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

fn start() -> T {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    simprofile::start(&sim);
    simpower::start(&sim);
    let cfg = tempfile::tempdir().unwrap();
    let path = cfg.path().join("config.toml");
    std::fs::write(
        &path,
        format!("[link]\nhost_id = \"{WORK}\"\nhost_name = \"test-mac\"\n\n[profile]\nname = \"Work Mac\"\n"),
    )
    .unwrap();
    let private = Private::new();
    let service = common::service(
        ServiceOptions {
            config: Config::load(&path).unwrap(),
            config_path: path,
            connector: sim.connector(),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: Default::default(),
        },
        &private,
    );
    let h = service.handle();
    T {
        t: Harness {
            sim,
            service: Some(service),
            h,
            sd,
            store: tempfile::tempdir().unwrap(),
            private,
        },
        cfg,
    }
}

fn config_path(t: &T) -> PathBuf {
    t.cfg.path().join("config.toml")
}

fn profile(t: &T) -> &ProfileFeature {
    t.h.feature::<ProfileFeature>().unwrap()
}

fn theme(t: &T) -> &ThemeFeature {
    t.h.feature::<ThemeFeature>().unwrap()
}

fn theme_changes(t: &T) -> u64 {
    sections(&t.h).unwrap().changed_count("theme")
}

/// The `theme.cbor` of the snapshot the profile feature syncs.
fn snapshot_theme(t: &T) -> Option<Vec<u8>> {
    profile(t)
        .snapshot()
        .sections
        .get("theme")
        .map(|f| f.content.bytes.clone())
}

/// `theme.cbor` of this computer's profile on the simulated device.
fn device_theme(t: &T) -> Option<Vec<u8>> {
    std::fs::read(t.sim.root().join(format!("hosts/{WORK}/theme.cbor"))).ok()
}

fn begins(t: &T) -> u64 {
    t.sim.with(|s| s.count(7, pm::BEGIN))
}

async fn call(t: &T, method: &str, params: Value) -> Result<Value, m80_ipc::rpc::ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn ok(t: &T, method: &str, params: Value) -> Value {
    call(t, method, params)
        .await
        .unwrap_or_else(|e| panic!("{method}: {e:?}"))
}

async fn until(t: &T, what: &str, pred: impl Fn(&Profile) -> bool) -> Profile {
    let f = profile(t);
    let mut rx = f.subscribe_notes();
    timeout(S(3600), async {
        loop {
            let p = f.get();
            if pred(&p) {
                return p;
            }
            let _ = rx.recv().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for: {what} (profile: {:?})", f.get()))
}

/// Waits until the profile's `theme` section is `bytes` (built) and that rev is synced.
async fn synced_with(t: &T, bytes: &[u8]) -> Profile {
    let sha = m80_proto::to_hex(&m80d::features::profile::snapshot::sha256(bytes));
    until(t, "the theme section built and synced", |p| {
        let theme = p.sections.iter().find(|s| s.name == "theme");
        theme.and_then(|s| s.sha256.as_deref()) == Some(sha.as_str()) && p.synced && !p.syncing
    })
    .await
}

async fn synced(t: &T) -> Profile {
    until(t, "synced", |p| p.synced && !p.syncing && p.error.is_none()).await
}

fn fixture(rel: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts")
        .join(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// The `dusk` user theme of the theme contract's fixtures.
fn dusk() -> Value {
    fixture("theme/fixtures/ipc_theme_get.json")["result"]["source"].clone()
}

fn write_json(dir: &std::path::Path, name: &str, v: &Value) -> String {
    let p = dir.join(name);
    std::fs::write(&p, serde_json::to_vec_pretty(v).unwrap()).unwrap();
    p.display().to_string()
}

fn active_id(t: &T) -> String {
    theme(t).active().id
}

// ---------------------------------------------------------------------------------------------
// the real theme provider, driven by the real profile feature

/// Registered at start and built once at once: the first snapshot (and the device, after the
/// first sync) carries the theme feature's own section bytes.
#[tokio::test(start_paused = true)]
async fn the_real_theme_section_is_built_after_registration_and_reaches_the_device() {
    let t = start();
    let reg = sections(&t.h).unwrap();
    // Subset checks while wave 3 adds providers (stats, home, deck) and handlers (brightness): the
    // exact lists come back at integration (gaps1 S6, imaging W8).
    assert!(
        reg.names().contains(&"theme"),
        "the theme feature registered its provider at start"
    );
    let keys = device_settings(&t.h).unwrap().keys();
    assert!(
        keys.contains(&"power.override") && keys.contains(&"theme"),
        "and both real handlers: {keys:?}"
    );
    let p = synced(&t).await;
    let bytes = theme(&t).section_bytes();
    assert_eq!(snapshot_theme(&t), Some(bytes.clone()));
    let s = p
        .sections
        .iter()
        .find(|s| s.name == "theme")
        .expect("theme section");
    assert_eq!(
        (s.bytes, s.error.as_deref()),
        (Some(bytes.len() as u64), None)
    );
    assert_eq!(device_theme(&t), Some(bytes));
    assert_eq!(
        theme_changes(&t),
        0,
        "no change yet: built because it registered"
    );
    t.t.shutdown().await;
}

/// A theme change is built 200 ms after `changed` (never sooner) and synced; a call that leaves the
/// section bytes as they are calls no `changed`, keeps the rev and sends nothing.
#[tokio::test(start_paused = true)]
async fn a_theme_change_is_built_200_ms_later_and_the_rev_moves_only_with_the_bytes() {
    let t = start();
    let p0 = synced(&t).await;
    let (bytes0, changes0, begins0) = (theme(&t).section_bytes(), theme_changes(&t), begins(&t));

    // the effective theme again, then only the scope (the "this computer" slot starts as a copy of
    // the global one): same bytes → no changed(), same rev, nothing sent
    ok(&t, "theme.set", json!({"id": "graphite"})).await;
    ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(theme(&t).section_bytes(), bytes0);
    sleep(S(2)).await;
    assert_eq!(theme_changes(&t), changes0);
    assert_eq!(
        (profile(&t).get().rev, begins(&t)),
        (p0.rev.clone(), begins0)
    );

    // a real change: changed() once, the snapshot keeps the old bytes for 200 ms, then has the new
    ok(&t, "theme.set", json!({"id": "paper"})).await;
    let t0 = Instant::now();
    let bytes1 = theme(&t).section_bytes();
    assert_ne!(bytes1, bytes0);
    assert_eq!(theme_changes(&t), changes0 + 1);
    sleep_until(t0 + MS(199)).await;
    assert_eq!(
        snapshot_theme(&t),
        Some(bytes0.clone()),
        "not built before 200 ms"
    );
    assert_eq!(profile(&t).get().rev, p0.rev);
    sleep_until(t0 + MS(201)).await;
    assert_eq!(
        snapshot_theme(&t),
        Some(bytes1.clone()),
        "built 200 ms after changed()"
    );
    let p1 = synced(&t).await;
    assert_ne!(p1.rev, p0.rev);
    assert_eq!(device_theme(&t), Some(bytes1.clone()));
    assert_eq!(begins(&t), begins0 + 1);

    // back to graphite: the bytes and the rev of before
    ok(&t, "theme.set", json!({"id": "graphite"})).await;
    let p2 = until(&t, "graphite again, synced", |p| {
        p.rev == p0.rev && p.synced && !p.syncing
    })
    .await;
    assert_eq!(p2.rev, p0.rev);
    assert_eq!(device_theme(&t), Some(bytes0));
    t.t.shutdown().await;
}

async fn sleep_until(at: Instant) {
    tokio::time::sleep_until(at).await;
}

/// profile.export carries the theme feature's part; profile.import gives it back through
/// `check_import` + `apply_import`, which calls `changed("theme")` from inside the profile feature's
/// own call (re-entry), and the new section is built and synced like any change.
#[tokio::test(start_paused = true)]
async fn profile_export_and_import_carry_the_real_theme_part() {
    let t = start();
    synced(&t).await;
    let files = tempfile::tempdir().unwrap();
    let src = write_json(files.path(), "dusk.json", &dusk());
    ok(&t, "theme.import", json!({"path": src})).await;
    ok(
        &t,
        "theme.set",
        json!({"id": "dusk", "scope": "this_computer"}),
    )
    .await;
    assert_eq!(active_id(&t), "dusk");
    let dusk_bytes = theme(&t).section_bytes();
    synced_with(&t, &dusk_bytes).await;

    // export: the archive's theme part is the feature's own (README "Profile part")
    let archive = files.path().join("Work Mac.m80profile");
    ok(
        &t,
        "profile.export",
        json!({"path": archive.display().to_string()}),
    )
    .await;
    let a: Value = serde_json::from_slice(&std::fs::read(&archive).unwrap()).unwrap();
    assert_eq!(
        a["parts"],
        json!({"theme": {"scope": "this_computer", "this_computer": "dusk", "user_themes": [dusk()]}})
    );

    // change everything the part covers, then import
    ok(&t, "theme.set", json!({"scope": "global"})).await;
    ok(&t, "theme.delete", json!({"id": "dusk"})).await;
    assert_eq!(active_id(&t), "graphite");
    assert!(!t.private.data_dir().join("themes/dusk.json").exists());
    synced_with(&t, &theme(&t).section_bytes()).await;
    let before = theme_changes(&t);
    let r = timeout(
        S(30),
        call(
            &t,
            "profile.import",
            json!({"path": archive.display().to_string(), "replace": true}),
        ),
    )
    .await
    .expect("profile.import returns (the re-entrant changed() does not block)")
    .unwrap();
    assert_eq!(r, json!({"parts": ["theme"]}));
    assert_eq!(
        theme_changes(&t),
        before + 1,
        "apply_import called changed() itself"
    );
    assert_eq!(active_id(&t), "dusk");
    assert_eq!(
        theme(&t).slots().scope,
        m80_ipc::api::theme::Scope::ThisComputer
    );
    assert!(t.private.data_dir().join("themes/dusk.json").is_file());
    assert_eq!(theme(&t).section_bytes(), dusk_bytes);
    synced_with(&t, &dusk_bytes).await;
    assert_eq!(snapshot_theme(&t), Some(dusk_bytes.clone()));
    assert_eq!(device_theme(&t), Some(dusk_bytes.clone()));

    // a part the theme feature refuses (check_import): -32602, nothing applied
    let mut bad = a.clone();
    bad["parts"]["theme"]["scope"] = json!("mine");
    let bad_path = write_json(files.path(), "bad.m80profile", &bad);
    let changes = theme_changes(&t);
    let e = call(
        &t,
        "profile.import",
        json!({"path": bad_path, "replace": true}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, -32602, "{e:?}");
    assert_eq!(
        (active_id(&t), theme_changes(&t)),
        ("dusk".to_string(), changes)
    );

    // an archive without a theme part resets the scope (user themes stay)
    let mut none = a.clone();
    none["parts"] = json!({});
    let none_path = write_json(files.path(), "none.m80profile", &none);
    ok(
        &t,
        "profile.import",
        json!({"path": none_path, "replace": true}),
    )
    .await;
    assert_eq!(theme(&t).slots().scope, m80_ipc::api::theme::Scope::Global);
    assert_eq!(active_id(&t), "graphite");
    assert!(t.private.data_dir().join("themes/dusk.json").is_file());
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the real settings_device feature and the real handlers (real clock, as settings_device.rs)

fn changed_payload(fixture_name: &str) -> Vec<u8> {
    let f = fixture(&format!("settings-device/fixtures/{fixture_name}"));
    json_to_cbor(&f["payload"]).unwrap().to_canonical()
}

fn changed(key: &str, value: V) -> Vec<u8> {
    V::Map(vec![
        (V::text("key"), V::text(key)),
        (V::text("value"), value),
    ])
    .to_canonical()
}

async fn send(t: &T, payload: Vec<u8>) -> Result<Frame, LinkError> {
    t.sim.request_raw(0, CHANGED, payload).await
}

/// The RSP's `{"ok": true}` (None) or `{"ok": false, "reason"}` (Some(reason)).
fn answer(r: &Result<Frame, LinkError>) -> Option<String> {
    let f = r.as_ref().expect("an RSP");
    assert_eq!((f.chan, f.kind, f.method), (0, Kind::Rsp, CHANGED));
    let v = m80d::convert::cbor_to_json(&V::decode_exact(&f.payload).unwrap());
    match v["ok"].as_bool() {
        Some(true) => None,
        Some(false) => Some(v["reason"].as_str().unwrap().to_owned()),
        _ => panic!("not an answer: {v}"),
    }
}

fn sim_override(t: &T) -> Option<(bool, &'static str)> {
    t.sim.with(|s| {
        let p = s.ext_ref::<PowerState>().expect("power state");
        p.override_mode.map(|o| {
            (
                matches!(o, ActiveOverride::Awake { .. }),
                p.ovr_origin().unwrap(),
            )
        })
    })
}

/// A theme picked on the keyboard: CHANGED `theme` → the theme feature applies it like
/// `theme.set {"id"}` (slot, config.toml, `changed("theme")`, then the profile sync carries it
/// back to the device); a wrong type and an unknown id are rejections, not errors.
#[tokio::test]
async fn a_theme_picked_on_the_keyboard_is_applied_by_the_real_theme_feature() {
    let t = start();
    t.linked(1).await;
    synced(&t).await;
    let before = theme_changes(&t);
    let r = send(&t, changed_payload("changed_theme.json")).await;
    assert_eq!(answer(&r), None);
    assert_eq!(active_id(&t), "paper");
    assert_eq!(theme_changes(&t), before + 1);
    let cfg: m80d::features::theme::store::ThemeSection = Config::load(&config_path(&t))
        .unwrap()
        .section("theme")
        .unwrap();
    assert_eq!(cfg.global.as_deref(), Some("paper"));
    let bytes = theme(&t).section_bytes();
    synced_with(&t, &bytes).await;
    assert_eq!(device_theme(&t), Some(bytes));

    assert_eq!(
        answer(&send(&t, changed("theme", V::text("nope"))).await).as_deref(),
        Some("unknown theme")
    );
    assert_eq!(
        answer(&send(&t, changed("theme", V::Integer(3))).await).as_deref(),
        Some("unknown theme")
    );
    assert_eq!(active_id(&t), "paper");
    let recent = ok(&t, "settings_device.get", json!({})).await;
    let keys = recent["keys"].as_array().unwrap();
    assert!(
        keys.contains(&json!("power.override")) && keys.contains(&json!("theme")),
        "{keys:?}"
    );
    t.t.shutdown().await;
}

/// Keep awake / Sleep now on the keyboard: CHANGED `power.override` → the power feature sends
/// OVERRIDE (the device's override becomes a `link` one) and then records it; rejections
/// `not supported` (a value power.override refuses) and `not accepted` (the device refuses it).
#[tokio::test]
async fn keep_awake_on_the_keyboard_reaches_the_device_as_a_link_override() {
    let t = start();
    t.linked(1).await;
    let power = t.h.feature::<PowerFeature>().unwrap();
    let r = send(&t, changed_payload("changed_awake.json")).await;
    assert_eq!(answer(&r), None);
    assert_eq!(sim_override(&t), Some((true, "link")));
    let g = power.get();
    let o = g.override_.expect("recorded after the OVERRIDE");
    assert_eq!(o.mode, "awake");
    assert!(o.until_ms.is_some(), "for_s 3600: an end");

    let r = send(&t, changed_payload("changed_sleep.json")).await;
    assert_eq!(answer(&r), None);
    assert_eq!(sim_override(&t), Some((false, "link")));
    let r = send(&t, changed_payload("changed_none.json")).await;
    assert_eq!(answer(&r), None);
    assert_eq!(sim_override(&t), None);
    assert!(power.get().override_.is_none());

    let nap = V::Map(vec![(V::text("mode"), V::text("nap"))]);
    assert_eq!(
        answer(&send(&t, changed("power.override", nap)).await).as_deref(),
        Some("not supported")
    );
    assert_eq!(
        answer(&send(&t, changed("power.override", V::text("awake"))).await).as_deref(),
        Some("not supported"),
        "a wrong type is a rejection"
    );
    let too_long = V::Map(vec![
        (V::text("mode"), V::text("awake")),
        (V::text("for_s"), V::Integer(31 * 24 * 3600)),
    ]);
    assert_eq!(
        answer(&send(&t, changed("power.override", too_long)).await).as_deref(),
        Some("not accepted")
    );
    assert!(
        power.get().override_.is_none(),
        "nothing recorded when the OVERRIDE fails"
    );
    t.t.shutdown().await;
}

/// The theme handler needs no link (the settings_device feature may run `apply` while it is down).
#[tokio::test]
async fn the_theme_handler_applies_with_the_link_down() {
    let t = start();
    t.sim.set_online(false);
    let h = theme(&t).pick_handler();
    assert_eq!(h.apply(&t.h, V::text("ember")).await, Ok(()));
    assert_eq!(active_id(&t), "ember");
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// one config.toml, several writers

/// power.set_policy, theme.set and profile.rename at the same time, many times, each from its own
/// thread: every feature's last write is in config.toml (they share the service's one config
/// writer; each used to rewrite the whole file under its own lock, so one could put back what
/// another had just replaced).
#[tokio::test]
async fn concurrent_config_writes_from_three_features_lose_nothing() {
    let t = start();
    t.linked(1).await;
    const N: u32 = 25;
    const IDS: [&str; 4] = ["paper", "ember", "slate", "midnight"];
    // each writer on its own OS thread and runtime, so the writes really overlap
    let writer = |calls: Vec<(&'static str, Value)>| {
        let h = t.h.clone();
        tokio::task::spawn_blocking(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                for (m, p) in calls {
                    m80d::ipc::dispatch(&h, m, Some(p))
                        .await
                        .unwrap_or_else(|e| panic!("{m}: {e:?}"));
                }
            })
        })
    };
    let power = writer(
        (1..=N)
            .map(|i| {
                (
                    "power.set_policy",
                    json!({"policy": {"dim_after_s": 100 + i}}),
                )
            })
            .collect(),
    );
    let themes = writer(
        (1..=N)
            .map(|i| ("theme.set", json!({"id": IDS[i as usize % IDS.len()]})))
            .collect(),
    );
    let names = writer(
        (1..=N)
            .map(|i| ("profile.rename", json!({"name": format!("Mac {i}")})))
            .collect(),
    );
    let (a, b, c) = tokio::join!(power, themes, names);
    a.unwrap();
    b.unwrap();
    c.unwrap();
    let cfg = Config::load(&config_path(&t)).unwrap();
    let power: m80d::features::power::store::PowerSection = cfg.section("power").unwrap();
    let theme_sec: m80d::features::theme::store::ThemeSection = cfg.section("theme").unwrap();
    let prof: m80d::features::profile::store::ProfileSection = cfg.section("profile").unwrap();
    assert_eq!(power.global.and_then(|g| g.dim_after_s), Some(100 + N));
    assert_eq!(
        theme_sec.global.as_deref(),
        Some(IDS[N as usize % IDS.len()])
    );
    assert_eq!(prof.name.as_deref(), Some(format!("Mac {N}").as_str()));
    assert_eq!(cfg.link.host_id, WORK, "the rest of the file is kept");
    t.t.shutdown().await;
}
