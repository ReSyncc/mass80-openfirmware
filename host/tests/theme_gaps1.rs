//! theme: the gaps1 additions (`docs/contracts/gaps1/README.md` "Row 7" theme part, "Row 40"):
//! `theme.get {"slot"}` and `slots`, `theme.set {"id", "slot"}`, `theme.save`, with the contract's
//! fixtures (`docs/contracts/gaps1/fixtures/ipc_theme_*.json`, one consistent state: the built-ins
//! and dusk, dusk active in this computer's slot, global graphite). The profile seam is the built
//! feature: `changed("theme")` is checked with `changed_count`.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::theme::{
    Scope, ThemeGet, ThemeNote, ThemeSaveParams, ThemeSaveResult, ThemeSetParams, ThemeSetResult,
};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::Connector;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::profile;
use m80d::features::theme::store::{Slots, ThemeSection};
use m80d::features::theme::{ThemeFeature, ThemeStoreDir};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, Feature, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::time::timeout;

/// The fixtures' state (the harness has no `link.host_id`: this computer's key is `local`).
const DUSK_CONFIG: &str =
    "[theme]\nscope = \"this_computer\"\nglobal = \"graphite\"\n\n[theme.computers]\nlocal = \"dusk\"\n";

struct T {
    t: Harness,
    cfg_dir: TempDir,
    store_dir: TempDir,
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(p: &Path) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// A fixture of this contract.
fn gaps1(name: &str) -> Value {
    read_json(&root().join("docs/contracts/gaps1/fixtures").join(name))
}

/// A fixture of the theme contract.
fn theme_fx(name: &str) -> Value {
    read_json(&root().join("docs/contracts/theme/fixtures").join(name))
}

fn dusk() -> Value {
    theme_fx("ipc_theme_get.json")["result"]["source"].clone()
}

/// A valid user theme `id` from a built-in source.
fn user_theme(id: &str, base: &str) -> Value {
    let mut v = theme_fx(&format!("source_{base}.json"));
    v["id"] = json!(id);
    v["name"] = json!(format!("User {id}"));
    v
}

fn start(config: &str, users: &[(&str, Value)]) -> T {
    let cfg_dir = tempfile::tempdir().unwrap();
    std::fs::write(cfg_dir.path().join("config.toml"), config).unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    for (id, src) in users {
        let text = serde_json::to_string_pretty(src).unwrap();
        std::fs::write(store_dir.path().join(format!("{id}.json")), text).unwrap();
    }
    start_in(cfg_dir, store_dir)
}

fn start_in(cfg_dir: TempDir, store_dir: TempDir) -> T {
    let sd = tempfile::tempdir().unwrap();
    let plugins = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let path = cfg_dir.path().join("config.toml");
    let mut config = Config::load(&path).unwrap();
    config.plugins.store_dir = plugins.path().display().to_string();
    let mut extensions = Extensions::default();
    extensions.insert(ThemeStoreDir(store_dir.path().to_path_buf()));
    let connector: Arc<dyn Connector> = sim.connector();
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config,
            config_path: path,
            connector,
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions,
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
            store: plugins,
            private,
        },
        cfg_dir,
        store_dir,
    }
}

fn start_dusk() -> T {
    start(DUSK_CONFIG, &[("dusk", dusk())])
}

async fn restart(t: T) -> T {
    let T {
        t,
        cfg_dir,
        store_dir,
    } = t;
    t.shutdown().await;
    start_in(cfg_dir, store_dir)
}

async fn call(t: &T, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.t.h, method, Some(params)).await
}

async fn ok(t: &T, method: &str, params: Value) -> Value {
    call(t, method, params.clone())
        .await
        .unwrap_or_else(|e| panic!("{method} {params}: {e:?}"))
}

async fn err(t: &T, method: &str, params: Value) -> ErrorObject {
    match call(t, method, params.clone()).await {
        Ok(v) => panic!("{method} {params}: expected an error, got {v}"),
        Err(e) => e,
    }
}

fn data_key(e: &ErrorObject) -> String {
    e.data
        .as_ref()
        .and_then(|d| d["key"].as_str())
        .unwrap_or("")
        .to_owned()
}

fn feature(t: &T) -> &ThemeFeature {
    t.t.h.feature::<ThemeFeature>().unwrap()
}

fn changed(t: &T) -> u64 {
    profile::sections(&t.t.h)
        .expect("profile feature")
        .changed_count("theme")
}

fn active_id(t: &T) -> String {
    feature(t).active().id
}

fn config_text(t: &T) -> String {
    std::fs::read_to_string(t.cfg_dir.path().join("config.toml")).unwrap()
}

/// The `[theme]` section as written.
fn theme_section(t: &T) -> ThemeSection {
    Config::load(&t.cfg_dir.path().join("config.toml"))
        .unwrap()
        .section("theme")
        .unwrap()
}

fn computer(s: &ThemeSection) -> Option<&str> {
    s.computers.get("local").map(String::as_str)
}

fn slots(v: &Value) -> Value {
    v["slots"].clone()
}

async fn next_note(rx: &mut broadcast::Receiver<ThemeNote>) -> ThemeNote {
    timeout(Duration::from_secs(60), rx.recv())
        .await
        .expect("a theme notification")
        .unwrap()
}

fn no_note(rx: &mut broadcast::Receiver<ThemeNote>) {
    match rx.try_recv() {
        Err(broadcast::error::TryRecvError::Empty) => {}
        other => panic!("unexpected notification: {other:?}"),
    }
}

/// Nothing a refused call may change: the theme in effect, the slots, the section, the config,
/// the store, `changed` and the notifications.
struct Unchanged {
    active: String,
    slots: Slots,
    section: Vec<u8>,
    config: String,
    store: Vec<String>,
    changed: u64,
}

fn store_names(t: &T) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(t.store_dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn snapshot(t: &T) -> Unchanged {
    Unchanged {
        active: active_id(t),
        slots: feature(t).slots(),
        section: feature(t).section_bytes(),
        config: config_text(t),
        store: store_names(t),
        changed: changed(t),
    }
}

#[track_caller]
fn assert_unchanged(t: &T, before: &Unchanged, what: &str) {
    assert_eq!(active_id(t), before.active, "{what}: active");
    assert_eq!(feature(t).slots(), before.slots, "{what}: slots");
    assert_eq!(
        feature(t).section_bytes(),
        before.section,
        "{what}: section"
    );
    assert_eq!(config_text(t), before.config, "{what}: config.toml");
    assert_eq!(store_names(t), before.store, "{what}: store");
    assert_eq!(changed(t), before.changed, "{what}: changed");
}

// ---------------------------------------------------------------------------------------------
// the fixtures

#[tokio::test]
async fn result_fixtures_give_their_results() {
    for (name, method) in [
        ("ipc_theme_get_slot.json", "theme.get"),
        ("ipc_theme_set_slot.json", "theme.set"),
        ("ipc_theme_save.json", "theme.save"),
        ("ipc_theme_save_replace.json", "theme.save"),
    ] {
        let fx = gaps1(name);
        let t = start_dusk();
        let got = call(&t, method, fx["params"].clone())
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(got, fx["result"], "{name}");
        t.t.shutdown().await;
    }
}

#[tokio::test]
async fn error_fixtures_give_their_errors_and_change_nothing() {
    for (name, method) in [
        ("ipc_theme_set_slot_error.json", "theme.set"),
        ("ipc_theme_save_exists_error.json", "theme.save"),
        ("ipc_theme_save_invalid_error.json", "theme.save"),
    ] {
        let fx = gaps1(name);
        let t = start_dusk();
        let mut rx = feature(&t).subscribe_notes();
        let before = snapshot(&t);
        let e = err(&t, method, fx["params"].clone()).await;
        assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"], "{name}");
        assert_unchanged(&t, &before, name);
        no_note(&mut rx);
        t.t.shutdown().await;
    }
}

#[test]
fn the_fixtures_decode_into_the_typed_api() {
    let g: ThemeGet =
        serde_json::from_value(gaps1("ipc_theme_get_slot.json")["result"].clone()).unwrap();
    let s = g.slots.expect("slots");
    assert_eq!(
        (s.global.as_str(), s.this_computer.as_deref()),
        ("graphite", Some("dusk"))
    );
    let p: ThemeSetParams =
        serde_json::from_value(gaps1("ipc_theme_set_slot.json")["params"].clone()).unwrap();
    assert_eq!(
        (p.id.as_deref(), p.scope, p.slot),
        (Some("paper"), None, Some(Scope::Global))
    );
    let r: ThemeSetResult =
        serde_json::from_value(gaps1("ipc_theme_set_slot.json")["result"].clone()).unwrap();
    assert_eq!(r.active.id, "dusk");
    let p: ThemeSaveParams =
        serde_json::from_value(gaps1("ipc_theme_save_replace.json")["params"].clone()).unwrap();
    assert!(p.replace);
    assert_eq!(p.source, dusk());
    let r: ThemeSaveResult =
        serde_json::from_value(gaps1("ipc_theme_save.json")["result"].clone()).unwrap();
    assert_eq!(r.id, "tide");
    // typed params serialise back to the fixtures' params
    for name in ["ipc_theme_set_slot.json", "ipc_theme_set_slot_error.json"] {
        let fx = gaps1(name)["params"].clone();
        let p: ThemeSetParams = serde_json::from_value(fx.clone()).unwrap();
        assert_eq!(serde_json::to_value(p).unwrap(), fx, "{name}");
    }
    for name in ["ipc_theme_save.json", "ipc_theme_save_replace.json"] {
        let fx = gaps1(name)["params"].clone();
        let p: ThemeSaveParams = serde_json::from_value(fx.clone()).unwrap();
        assert_eq!(serde_json::to_value(p).unwrap(), fx, "{name}");
    }
}

// ---------------------------------------------------------------------------------------------
// theme.get: slot and slots

#[tokio::test]
async fn every_theme_get_reports_the_stored_slots() {
    let t = start_dusk();
    let both = json!({"global": "graphite", "this_computer": "dusk"});
    for params in [
        json!({}),
        json!({"id": "paper"}),
        json!({"slot": "global"}),
        json!({"slot": "this_computer"}),
        json!({"id": null, "slot": null}),
    ] {
        assert_eq!(
            slots(&ok(&t, "theme.get", params.clone()).await),
            both,
            "{params}"
        );
    }
    t.t.shutdown().await;
    // a fresh install: global graphite, this computer's slot never set (null)
    let t = start("", &[]);
    let g = ok(&t, "theme.get", json!({})).await;
    assert_eq!(
        slots(&g),
        json!({"global": "graphite", "this_computer": null})
    );
    // never set, it puts the global one in effect
    let g = ok(&t, "theme.get", json!({"slot": "this_computer"})).await;
    assert_eq!(
        (g["id"].as_str(), g["active"]["id"].as_str()),
        (Some("graphite"), Some("graphite"))
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn get_slot_describes_what_that_slot_puts_in_effect() {
    // global slate, this computer dusk (active)
    let config = DUSK_CONFIG.replace("global = \"graphite\"", "global = \"slate\"");
    let t = start(&config, &[("dusk", dusk())]);
    let g = ok(&t, "theme.get", json!({"slot": "global"})).await;
    assert_eq!(g["id"], "slate");
    assert_eq!(g["builtin"], true);
    assert_eq!(g["theme"], theme_fx("resolved_slate.json"));
    assert_eq!(g["active"]["id"], "dusk", "active is unchanged");
    let g = ok(&t, "theme.get", json!({"slot": "this_computer"})).await;
    assert_eq!(
        (g["id"].as_str(), g["builtin"].as_bool()),
        (Some("dusk"), Some(false))
    );
    assert_eq!(g["source"], dusk());
    assert_eq!(changed(&t), 0);
    assert_eq!(config_text(&t), config, "reading changes nothing");
    t.t.shutdown().await;
    // a slot naming a theme that is gone, or that fails the rules: graphite, as for the active slot
    let mut broken = dusk();
    broken["id"] = json!("broken");
    broken["neutrals"]["muted"] = broken["neutrals"]["surface"].clone();
    let config = "[theme]\nscope = \"this_computer\"\nglobal = \"gone\"\n\n[theme.computers]\nlocal = \"broken\"\n";
    let t = start(config, &[("broken", broken)]);
    for slot in ["global", "this_computer"] {
        let g = ok(&t, "theme.get", json!({"slot": slot})).await;
        assert_eq!(g["id"], "graphite", "{slot}");
        assert_eq!(g["errors"], json!([]), "{slot}");
    }
    assert_eq!(
        slots(&ok(&t, "theme.get", json!({})).await),
        json!({"global": "gone", "this_computer": "broken"}),
        "slots as stored"
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn get_slot_errors() {
    let t = start_dusk();
    let e = err(&t, "theme.get", json!({"id": "paper", "slot": "global"})).await;
    assert_eq!(
        (e.code, data_key(&e)),
        (code::INVALID_PARAMS, "slot".into())
    );
    for bad in [json!("mine"), json!(3), json!(true), json!({"x": 1})] {
        let e = err(&t, "theme.get", json!({ "slot": bad })).await;
        assert_eq!(
            (e.code, data_key(&e)),
            (code::INVALID_PARAMS, "slot".into()),
            "{bad}"
        );
    }
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// theme.set {"id", "slot"}

#[tokio::test]
async fn setting_the_inactive_global_slot_changes_the_config_only() {
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let section = feature(&t).section_bytes();
    let fx = gaps1("ipc_theme_set_slot.json");
    assert_eq!(
        ok(&t, "theme.set", fx["params"].clone()).await,
        fx["result"]
    );
    // the keyboard's section, the theme in effect and the scope stay; nothing is sent
    assert_eq!(feature(&t).section_bytes(), section);
    assert_eq!(changed(&t), 0);
    no_note(&mut rx);
    assert_eq!(active_id(&t), "dusk");
    // the configuration holds it
    let s = theme_section(&t);
    assert_eq!(s.scope, Scope::ThisComputer);
    assert_eq!(s.global.as_deref(), Some("paper"));
    assert_eq!(computer(&s), Some("dusk"));
    let g = ok(&t, "theme.get", json!({"slot": "global"})).await;
    assert_eq!(
        (g["id"].as_str(), g["active"]["id"].as_str()),
        (Some("paper"), Some("dusk"))
    );
    assert_eq!(
        slots(&g),
        json!({"global": "paper", "this_computer": "dusk"})
    );
    // the same again: nothing written
    let text = config_text(&t);
    ok(&t, "theme.set", fx["params"].clone()).await;
    assert_eq!(config_text(&t), text);
    // switching to the global scope now shows it
    let r = ok(&t, "theme.set", json!({"scope": "global"})).await;
    assert_eq!(r["active"]["id"], "paper");
    match next_note(&mut rx).await {
        ThemeNote::Active(a) => assert_eq!((a.id.as_str(), a.scope), ("paper", Scope::Global)),
        other => panic!("{other:?}"),
    }
    assert_eq!(changed(&t), 1);
    // and it survives a restart
    let t = restart(t).await;
    let g = ok(&t, "theme.get", json!({})).await;
    assert_eq!(
        slots(&g),
        json!({"global": "paper", "this_computer": "dusk"})
    );
    assert_eq!(active_id(&t), "paper");
    t.t.shutdown().await;
}

#[tokio::test]
async fn setting_the_inactive_this_computer_slot_changes_the_config_only() {
    let t = start("", &[("dusk", dusk())]);
    let mut rx = feature(&t).subscribe_notes();
    let section = feature(&t).section_bytes();
    let r = ok(
        &t,
        "theme.set",
        json!({"id": "dusk", "slot": "this_computer"}),
    )
    .await;
    assert_eq!(
        (r["active"]["id"].as_str(), r["active"]["scope"].as_str()),
        (Some("graphite"), Some("global"))
    );
    assert_eq!(feature(&t).section_bytes(), section);
    assert_eq!(changed(&t), 0);
    no_note(&mut rx);
    let s = theme_section(&t);
    assert_eq!(s.scope, Scope::Global);
    assert_eq!(computer(&s), Some("dusk"));
    assert_eq!(
        slots(&ok(&t, "theme.get", json!({})).await),
        json!({"global": "graphite", "this_computer": "dusk"})
    );
    // switching scope puts the slot as set in effect (not a copy of the global one)
    let r = ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(r["active"]["id"], "dusk");
    match next_note(&mut rx).await {
        ThemeNote::Active(a) => assert_eq!((a.id.as_str(), a.scope), ("dusk", Scope::ThisComputer)),
        other => panic!("{other:?}"),
    }
    assert_eq!(changed(&t), 1);
    t.t.shutdown().await;
}

#[tokio::test]
async fn setting_the_active_slot_is_exactly_theme_set_id() {
    for (scope_config, slot) in [
        (DUSK_CONFIG.to_string(), "this_computer"),
        (String::new(), "global"),
    ] {
        let a = start(&scope_config, &[("dusk", dusk())]);
        let b = start(&scope_config, &[("dusk", dusk())]);
        let mut rxa = feature(&a).subscribe_notes();
        let mut rxb = feature(&b).subscribe_notes();
        let ra = ok(&a, "theme.set", json!({"id": "paper", "slot": slot})).await;
        let rb = ok(&b, "theme.set", json!({"id": "paper"})).await;
        assert_eq!(ra, rb, "{slot}");
        assert_eq!(ra["active"]["id"], "paper");
        assert_eq!(next_note(&mut rxa).await, next_note(&mut rxb).await);
        no_note(&mut rxa);
        assert_eq!((changed(&a), changed(&b)), (1, 1));
        assert_eq!(feature(&a).section_bytes(), feature(&b).section_bytes());
        assert_eq!(theme_section(&a), theme_section(&b));
        a.t.shutdown().await;
        b.t.shutdown().await;
    }
}

/// The reviewer's case: this computer's scope active and its slot never set (a configuration written by
/// hand, or before this computer's slot was stored at the first use). It reads as the global slot, so a
/// plain write of the global slot would change what the keyboard shows; the copy it reads as is stored
/// first, in the same write.
#[tokio::test]
async fn a_global_edit_while_this_computers_slot_was_never_set_keeps_the_theme_in_effect() {
    let config = "[theme]\nscope = \"this_computer\"\nglobal = \"midnight\"\n";
    let t = start(config, &[]);
    assert_eq!(active_id(&t), "midnight");
    assert_eq!(
        slots(&ok(&t, "theme.get", json!({})).await),
        json!({"global": "midnight", "this_computer": null})
    );
    let mut rx = feature(&t).subscribe_notes();
    let section = feature(&t).section_bytes();
    let r = ok(&t, "theme.set", json!({"id": "paper", "slot": "global"})).await;
    assert_eq!(r["active"]["id"], "midnight");
    assert_eq!(r["active"]["scope"], "this_computer");
    assert_eq!(
        feature(&t).section_bytes(),
        section,
        "the keyboard's theme is unchanged"
    );
    assert_eq!(changed(&t), 0);
    no_note(&mut rx);
    let s = theme_section(&t);
    assert_eq!(s.scope, Scope::ThisComputer);
    assert_eq!(s.global.as_deref(), Some("paper"));
    assert_eq!(computer(&s), Some("midnight"), "the copy, stored");
    let g = ok(&t, "theme.get", json!({"slot": "global"})).await;
    assert_eq!(g["id"], "paper");
    assert_eq!(
        slots(&g),
        json!({"global": "paper", "this_computer": "midnight"})
    );
    // after a restart too
    let t = restart(t).await;
    assert_eq!(active_id(&t), "midnight");
    assert_eq!(feature(&t).section_bytes(), section);
    t.t.shutdown().await;
    // with the global scope active, this computer's slot keeps following the global one
    let t = start("[theme]\nglobal = \"midnight\"\n", &[]);
    let r = ok(&t, "theme.set", json!({"id": "paper", "slot": "global"})).await;
    assert_eq!(r["active"]["id"], "paper");
    assert!(
        theme_section(&t).computers.is_empty(),
        "{}",
        config_text(&t)
    );
    assert_eq!(
        slots(&ok(&t, "theme.get", json!({})).await),
        json!({"global": "paper", "this_computer": null})
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn set_slot_errors_change_nothing() {
    let mut broken = dusk();
    broken["id"] = json!("broken");
    broken["neutrals"]["muted"] = broken["neutrals"]["surface"].clone();
    let t = start(DUSK_CONFIG, &[("dusk", dusk()), ("broken", broken)]);
    let mut rx = feature(&t).subscribe_notes();
    let before = snapshot(&t);
    for (params, key) in [
        (json!({"slot": "global"}), "id"),
        (json!({"slot": "this_computer", "id": null}), "id"),
        (json!({"slot": "global", "scope": "global"}), "slot"),
        (
            json!({"id": "paper", "slot": "global", "scope": "this_computer"}),
            "slot",
        ),
        (json!({"id": "paper", "slot": "mine"}), "slot"),
        (json!({"id": "paper", "slot": 1}), "slot"),
        (json!({"id": "nope", "slot": "global"}), "id"),
        (json!({"id": 7, "slot": "global"}), "id"),
    ] {
        let e = err(&t, "theme.set", params.clone()).await;
        assert_eq!(
            (e.code, data_key(&e)),
            (code::INVALID_PARAMS, key.into()),
            "{params}"
        );
    }
    // a stored theme that fails the rules: the errors, as theme.set {"id"} reports them
    let e = err(&t, "theme.set", json!({"id": "broken", "slot": "global"})).await;
    let plain = err(&t, "theme.set", json!({"id": "broken"})).await;
    assert_eq!(e, plain);
    assert_eq!(data_key(&e), "id");
    assert!(!e.data.unwrap()["errors"].as_array().unwrap().is_empty());
    assert_unchanged(&t, &before, "refused");
    no_note(&mut rx);
    t.t.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_config_write_of_the_inactive_slot_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let before = snapshot(&t);
    let dir = t.cfg_dir.path().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let e = call(&t, "theme.set", json!({"id": "paper", "slot": "global"})).await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(e.unwrap_err().code, code::IO_ERROR);
    assert_unchanged(&t, &before, "config not writable");
    no_note(&mut rx);
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// theme.save

#[tokio::test]
async fn save_stores_the_same_file_import_stores() {
    let src = gaps1("ipc_theme_save.json")["params"]["source"].clone();
    // one service saves it inline ...
    let a = start_dusk();
    let mut rx = feature(&a).subscribe_notes();
    assert_eq!(
        ok(&a, "theme.save", json!({"source": src})).await,
        json!({"id": "tide"})
    );
    // not activated; the set of themes changed (tide travels in alt: the section changed)
    assert_eq!(active_id(&a), "dusk");
    match next_note(&mut rx).await {
        ThemeNote::Themes(l) => assert!(l.iter().any(|i| i.id == "tide" && i.on_keyboard)),
        other => panic!("{other:?}"),
    }
    no_note(&mut rx);
    assert_eq!(changed(&a), 1);
    // ... the other imports it from a file
    let b = start_dusk();
    let files = tempfile::tempdir().unwrap();
    let p = files.path().join("tide.json");
    std::fs::write(&p, serde_json::to_string_pretty(&src).unwrap()).unwrap();
    ok(&b, "theme.import", json!({"path": p.display().to_string()})).await;
    let file = |t: &T| std::fs::read(t.store_dir.path().join("tide.json")).unwrap();
    assert_eq!(file(&a), file(&b), "byte for byte");
    assert_eq!(
        ok(&a, "theme.get", json!({"id": "tide"})).await,
        ok(&b, "theme.get", json!({"id": "tide"})).await
    );
    assert_eq!(
        ok(&a, "theme.list", json!({})).await,
        ok(&b, "theme.list", json!({})).await
    );
    assert_eq!(feature(&a).section_bytes(), feature(&b).section_bytes());
    b.t.shutdown().await;
    // stored: a restart lists it
    let a = restart(a).await;
    assert_eq!(
        ok(&a, "theme.get", json!({"id": "tide"})).await["source"],
        src,
        "the source as stored"
    );
    a.t.shutdown().await;
}

#[tokio::test]
async fn save_refuses_a_builtin_id_and_an_existing_one_without_replace() {
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let before = snapshot(&t);
    for replace in [false, true] {
        let e = err(
            &t,
            "theme.save",
            json!({"source": theme_fx("source_graphite.json"), "replace": replace}),
        )
        .await;
        assert_eq!(
            (e.code, data_key(&e)),
            (code::INVALID_PARAMS, "id".into()),
            "{replace}"
        );
    }
    let e = err(&t, "theme.save", json!({"source": dusk()})).await;
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        gaps1("ipc_theme_save_exists_error.json")["error"]
    );
    let e = err(
        &t,
        "theme.save",
        json!({"source": dusk(), "replace": false}),
    )
    .await;
    assert_eq!(data_key(&e), "id");
    assert_unchanged(&t, &before, "refused");
    no_note(&mut rx);
    // replacing with an identical source changes nothing either (same file, same section)
    assert_eq!(
        ok(&t, "theme.save", json!({"source": dusk(), "replace": true})).await,
        json!({"id": "dusk"})
    );
    assert_unchanged(&t, &before, "identical replacement");
    no_note(&mut rx);
    t.t.shutdown().await;
}

#[tokio::test]
async fn save_over_the_effective_theme_sends_active_then_themes() {
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let mut src = dusk();
    src["name"] = json!("Dusk at night");
    ok(&t, "theme.save", json!({"source": src, "replace": true})).await;
    match next_note(&mut rx).await {
        ThemeNote::Active(a) => {
            assert_eq!(
                (a.id.as_str(), a.theme.name.as_str()),
                ("dusk", "Dusk at night")
            )
        }
        other => panic!("{other:?}"),
    }
    match next_note(&mut rx).await {
        ThemeNote::Themes(l) => assert!(l
            .iter()
            .any(|i| i.id == "dusk" && i.name == "Dusk at night")),
        other => panic!("{other:?}"),
    }
    no_note(&mut rx);
    assert_eq!(changed(&t), 1, "the section carries the effective theme");
    assert_eq!(active_id(&t), "dusk");
    t.t.shutdown().await;
}

#[tokio::test]
async fn save_param_and_source_errors() {
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let before = snapshot(&t);
    // absent
    for params in [json!({}), json!({"source": null}), json!({"replace": true})] {
        let e = err(&t, "theme.save", params.clone()).await;
        assert_eq!(
            (e.code, e.data.clone()),
            (code::INVALID_PARAMS, Some(json!({"key": "source"}))),
            "{params}"
        );
    }
    // larger than 64 KiB serialised compactly (checked before anything else: no errors list)
    let mut big = user_theme("big", "slate");
    big["padding"] = json!("x".repeat(64 * 1024));
    let e = err(&t, "theme.save", json!({"source": big})).await;
    assert_eq!(e.data, Some(json!({"key": "source"})));
    // the limit is the compact form: just under it is checked as a source (here: an unknown member)
    let mut near = user_theme("near", "slate");
    near["padding"] = json!("");
    let room = 64 * 1024 - serde_json::to_vec(&near).unwrap().len();
    near["padding"] = json!("x".repeat(room));
    assert_eq!(serde_json::to_vec(&near).unwrap().len(), 64 * 1024);
    let e = err(&t, "theme.save", json!({"source": near})).await;
    assert_eq!(data_key(&e), "source");
    let errors = e.data.unwrap()["errors"].clone();
    assert_eq!(errors[0]["rule"], "source", "{errors}");
    // structural problems: one Problem with rule "source", as theme.validate reports it
    let mut missing = user_theme("missing", "slate");
    missing.as_object_mut().unwrap().remove("accent");
    for bad in [json!("a theme"), json!([1]), json!(7), missing] {
        let e = err(&t, "theme.save", json!({"source": bad.clone()})).await;
        assert_eq!(e.code, code::INVALID_PARAMS);
        let d = e.data.unwrap();
        assert_eq!(d["key"], "source", "{bad}");
        let v = ok(&t, "theme.validate", json!({"source": bad})).await;
        assert_eq!(d["errors"], v["errors"]);
        assert_eq!(d["errors"][0]["rule"], "source");
    }
    // a failed validation: every failed check, as theme.validate reports them
    let invalid = gaps1("ipc_theme_save_invalid_error.json")["params"]["source"].clone();
    let mut renamed = invalid.clone();
    renamed["id"] = json!("my-graphite");
    let e = err(&t, "theme.save", json!({"source": renamed})).await;
    let v = ok(&t, "theme.validate", json!({"source": invalid})).await;
    assert_eq!(e.data.unwrap()["errors"], v["errors"]);
    // replace must be a bool
    let e = err(
        &t,
        "theme.save",
        json!({"source": user_theme("x", "slate"), "replace": "yes"}),
    )
    .await;
    assert_eq!(data_key(&e), "replace");
    assert_unchanged(&t, &before, "refused");
    no_note(&mut rx);
    t.t.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn save_with_an_unwritable_store_stores_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let before = snapshot(&t);
    let store = t.store_dir.path().to_path_buf();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o500)).unwrap();
    let e = call(
        &t,
        "theme.save",
        json!({"source": user_theme("tide", "slate")}),
    )
    .await;
    let r = call(&t, "theme.save", json!({"source": dusk(), "replace": true})).await;
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(e.unwrap_err().code, code::IO_ERROR);
    assert_eq!(r.unwrap_err().code, code::IO_ERROR);
    assert_unchanged(&t, &before, "store not writable");
    no_note(&mut rx);
    t.t.shutdown().await;
}

#[tokio::test]
async fn save_is_a_method_of_the_theme_feature() {
    let t = start("", &[]);
    assert!(feature(&t).methods().contains(&"theme.save"));
    t.t.shutdown().await;
}
