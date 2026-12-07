//! theme: the m80d feature (service-lane acceptance tests of `docs/contracts/theme/README.md` and
//! the clarifications in `docs/contracts/theme/ipc.md`), with the contract's IPC fixtures. The
//! profile and settings-device seams are their stubs: registration is checked with
//! `ProfileSections::names` / `DeviceSettings::keys`, `changed("theme")` with `changed_count`, and
//! the section provider and the pick handler are called directly. Resolver, validator and encoder
//! conformance (every generated fixture) is in `crates/m80d/src/features/theme/tests.rs`.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::theme::{Active, Problem, Scope, ThemeInfo, ThemeNote};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::Connector;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::profile::{self, ProfileSections};
use m80d::features::settings_device::{self, Rejection};
use m80d::features::theme::{model, section, ThemeFeature, ThemeStoreDir};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::time::timeout;

const BUILTINS: [&str; 5] = ["graphite", "slate", "midnight", "ember", "paper"];

/// The fixtures' consistent state: `dusk` active in the "this computer" scope, global graphite.
/// The harness has no `link.host_id`, so this computer's key is `local`.
const DUSK_CONFIG: &str =
    "[theme]\nscope = \"this_computer\"\nglobal = \"graphite\"\n\n[theme.computers]\nlocal = \"dusk\"\n";

struct T {
    t: Harness,
    cfg_dir: TempDir,
    store_dir: TempDir,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> Value {
    let p = root().join("docs/contracts/theme/fixtures").join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn dusk() -> Value {
    fixture("ipc_theme_get.json")["result"]["source"].clone()
}

fn config_path(t: &T) -> PathBuf {
    t.cfg_dir.path().join("config.toml")
}

/// A service whose config.toml is `config` and whose theme store holds `users` (id, source).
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

/// Stops the service and starts a new one on the same config file and theme store.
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
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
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
    t.h.feature::<ThemeFeature>().unwrap()
}

fn sections(t: &T) -> Arc<ProfileSections> {
    profile::sections(&t.h).expect("profile feature")
}

fn changed(t: &T) -> u64 {
    sections(t).changed_count("theme")
}

fn active(t: &T) -> Active {
    feature(t).active()
}

fn hex(b: &[u8]) -> String {
    m80_proto::to_hex(b)
}

fn section_fixture(id: &str) -> String {
    fixture(&format!("section_{id}.json"))["cbor_hex"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn build(t: &T) -> Vec<u8> {
    let c = feature(t)
        .section_provider()
        .build()
        .unwrap()
        .expect("a theme section");
    assert!(c.assets.is_empty());
    c.bytes
}

/// A user theme `id` derived from a built-in source (a valid theme).
fn user_theme(id: &str, base: &str) -> Value {
    let mut v = fixture(&format!("source_{base}.json"));
    v["id"] = json!(id);
    v["name"] = json!(format!("User {id}"));
    v
}

fn resolved_user(src: &Value) -> m80d::features::theme::resolve::Resolved {
    let (_, r, f) = model::check(src).unwrap();
    assert!(f.is_empty());
    r
}

fn write(dir: &Path, name: &str, v: &Value) -> String {
    let p = dir.join(name);
    std::fs::write(&p, serde_json::to_string_pretty(v).unwrap()).unwrap();
    p.display().to_string()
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

// ---------------------------------------------------------------------------------------------
// registration (seam stubs)

#[tokio::test]
async fn registers_its_section_provider_and_pick_handler_at_start() {
    let t = start("", &[]);
    // (other features register their own sections and keys: check for ours only)
    assert!(sections(&t).names().contains(&"theme"));
    let ds = settings_device::device_settings(&t.h).expect("settings_device feature");
    assert!(ds.keys().contains(&"theme"));
    let p = feature(&t).section_provider();
    assert_eq!((p.name(), p.max_bytes()), ("theme", 8192));
    assert_eq!(feature(&t).pick_handler().key(), "theme");
    assert_eq!(changed(&t), 0, "starting changes nothing");
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// IPC fixtures (one consistent state: the built-ins + dusk, dusk active in "this computer")

#[tokio::test]
async fn ipc_fixtures_give_their_results() {
    for name in [
        "ipc_theme_list.json",
        "ipc_theme_get.json",
        "ipc_theme_set.json",
        "ipc_theme_set_scope_only.json",
        "ipc_theme_import.json",
        "ipc_theme_export.json",
        "ipc_theme_validate_ok.json",
        "ipc_theme_validate_invalid.json",
        "ipc_theme_delete.json",
    ] {
        let fx = fixture(name);
        let method = format!(
            "theme.{}",
            name["ipc_theme_".len()..].trim_end_matches(".json")
        );
        let method = match method.as_str() {
            "theme.set_scope_only" => "theme.set".to_string(),
            "theme.validate_ok" | "theme.validate_invalid" => "theme.validate".to_string(),
            _ => method,
        };
        let t = start_dusk();
        let files = tempfile::tempdir().unwrap();
        let mut params = fx["params"].clone();
        // the fixtures' paths name the author's home: the same files, here
        if method == "theme.import" {
            params["path"] = json!(write(files.path(), "dusk.json", &dusk()));
        }
        if method == "theme.export" {
            params["path"] = json!(files.path().join("dusk-copy.json").display().to_string());
        }
        let mut got = m80d::ipc::dispatch(&t.h, &method, Some(params.clone()))
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        if method == "theme.get" {
            // every theme.get also reports the stored slots (gaps1 "Row 7"; the theme fixture
            // predates them): the fixtures' state, and the rest exactly the fixture
            let slots = got.as_object_mut().unwrap().remove("slots");
            assert_eq!(
                slots,
                Some(json!({"global": "graphite", "this_computer": "dusk"})),
                "{name}"
            );
        }
        assert_eq!(got, fx["result"], "{name}");
        if method == "theme.export" {
            let text = std::fs::read_to_string(params["path"].as_str().unwrap()).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&text).unwrap(),
                dusk(),
                "exported source"
            );
        }
        t.t.shutdown().await;
    }
}

#[tokio::test]
async fn deleting_a_builtin_gives_the_fixture_error() {
    let t = start_dusk();
    let fx = fixture("ipc_theme_delete_builtin_error.json");
    let e = err(&t, "theme.delete", fx["params"].clone()).await;
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"]);
    t.t.shutdown().await;
}

#[tokio::test]
async fn the_set_fixture_is_followed_by_the_notification_fixture() {
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    ok(
        &t,
        "theme.set",
        fixture("ipc_theme_set.json")["params"].clone(),
    )
    .await;
    let n = next_note(&mut rx).await;
    assert_eq!(
        serde_json::to_value(&n).unwrap(),
        fixture("ipc_theme_notification.json")
    );
    no_note(&mut rx); // the set of themes did not change
    t.t.shutdown().await;
}

#[test]
fn resolved_builtins_in_the_ipc_fixtures_equal_the_resolved_fixtures() {
    fn walk(v: &Value, seen: &mut usize) {
        match v {
            Value::Object(m) => {
                if m.contains_key("colors") && m.contains_key("switches") {
                    let id = m["id"].as_str().unwrap();
                    if BUILTINS.contains(&id) {
                        assert_eq!(*v, fixture(&format!("resolved_{id}.json")), "{id}");
                        *seen += 1;
                    }
                }
                m.values().for_each(|x| walk(x, seen));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, seen)),
            _ => {}
        }
    }
    let mut seen = 0;
    for e in std::fs::read_dir(root().join("docs/contracts/theme/fixtures")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        if name.starts_with("ipc_theme_") {
            walk(&fixture(&name), &mut seen);
        }
    }
    assert!(seen >= 7, "{seen}");
}

// ---------------------------------------------------------------------------------------------
// built-ins, delete, notifications

#[tokio::test]
async fn builtins_can_be_neither_replaced_nor_deleted() {
    let t = start_dusk();
    let files = tempfile::tempdir().unwrap();
    let g = fixture("source_graphite.json");
    for replace in [false, true] {
        let e = err(
            &t,
            "theme.import",
            json!({"path": write(files.path(), "g.json", &g), "replace": replace}),
        )
        .await;
        assert_eq!((e.code, data_key(&e)), (code::INVALID_PARAMS, "id".into()));
    }
    for id in BUILTINS {
        let e = err(&t, "theme.delete", json!({"id": id})).await;
        assert_eq!(e.data.unwrap(), json!({"key": "id", "reason": "builtin"}));
    }
    let e = err(&t, "theme.delete", json!({"id": "nope"})).await;
    assert_eq!(e.data.unwrap(), json!({"key": "id", "reason": "unknown"}));
    assert_eq!(changed(&t), 0);
    t.t.shutdown().await;
}

#[tokio::test]
async fn deleting_the_active_user_theme_falls_back_to_graphite() {
    let t = start_dusk();
    assert_eq!(active(&t).id, "dusk");
    let mut rx = feature(&t).subscribe_notes();
    ok(&t, "theme.delete", json!({"id": "dusk"})).await;
    // active first, then the set of themes
    match next_note(&mut rx).await {
        ThemeNote::Active(a) => {
            assert_eq!((a.id.as_str(), a.scope), ("graphite", Scope::ThisComputer))
        }
        other => panic!("{other:?}"),
    }
    match next_note(&mut rx).await {
        ThemeNote::Themes(l) => assert_eq!(
            l.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            BUILTINS
        ),
        other => panic!("{other:?}"),
    }
    no_note(&mut rx);
    assert_eq!(changed(&t), 1);
    assert_eq!(hex(&build(&t)), section_fixture("graphite"));
    assert!(!t.store_dir.path().join("dusk.json").exists());
    let s = feature(&t).slots();
    assert_eq!(
        (s.global.as_str(), s.this_computer.as_deref()),
        ("graphite", Some("graphite"))
    );
    // persisted: a restart keeps it
    let t = restart(t).await;
    assert_eq!(active(&t).id, "graphite");
    assert_eq!(
        ok(&t, "theme.list", json!({})).await["themes"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn notifications_on_subscribe_and_on_change_over_the_socket() {
    use m80_ipc::api::Topic;
    use m80_ipc::local::Listener;
    use m80_ipc::Client;
    use tokio_util::sync::CancellationToken;

    let t = start_dusk();
    let dir = tempfile::tempdir().unwrap();
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-theme-test-{}", std::process::id())
    } else {
        dir.path().join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    let mut c = Client::connect(&path).await.unwrap();
    let mut notes = c.take_notifications().unwrap();
    let topic = Topic::named("theme").expect("topic theme");
    assert_eq!(
        c.subscribe(std::slice::from_ref(&topic))
            .await
            .unwrap()
            .topics,
        vec![topic]
    );
    async fn recv(n: &mut tokio::sync::mpsc::Receiver<m80_ipc::rpc::Notification>) -> Value {
        let n = timeout(Duration::from_secs(60), n.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(n.method, "theme");
        n.params
    }
    // on subscribe: active first, then themes
    let first = recv(&mut notes).await;
    assert_eq!(
        first,
        json!({"active": fixture("ipc_theme_get.json")["result"]["active"]})
    );
    let second = recv(&mut notes).await;
    assert_eq!(
        second,
        json!({"themes": fixture("ipc_theme_list.json")["result"]["themes"]})
    );
    // a change of the active theme: only `active`
    let r: Value = c.call("theme.set", &json!({"id": "paper"})).await.unwrap();
    assert_eq!(r, fixture("ipc_theme_set.json")["result"]);
    assert_eq!(
        recv(&mut notes).await,
        fixture("ipc_theme_notification.json")
    );
    // an import: only `themes`
    let files = tempfile::tempdir().unwrap();
    let p = write(files.path(), "tide.json", &user_theme("tide", "slate"));
    let r: Value = c.call("theme.import", &json!({"path": p})).await.unwrap();
    assert_eq!(r, json!({"id": "tide"}));
    let n = recv(&mut notes).await;
    let ids: Vec<&str> = n["themes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["graphite", "slate", "midnight", "ember", "paper", "dusk", "tide"]
    );
    // setting the effective theme again: no notification
    let _: Value = c.call("theme.set", &json!({"id": "paper"})).await.unwrap();
    let r: Value = c.call("theme.get", &json!({})).await.unwrap();
    assert_eq!(r["active"]["id"], "paper");
    assert!(
        timeout(Duration::from_millis(300), notes.recv())
            .await
            .is_err(),
        "no notification"
    );
    stop.cancel();
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// scope (as in power)

#[tokio::test]
async fn scope_as_in_power_and_it_survives_a_restart() {
    let t = start("", &[]);
    assert_eq!(
        (active(&t).id.as_str(), active(&t).scope),
        ("graphite", Scope::Global)
    );
    let r = ok(
        &t,
        "theme.set",
        json!({"id": "paper", "scope": "this_computer"}),
    )
    .await;
    assert_eq!(
        (r["active"]["id"].as_str(), r["active"]["scope"].as_str()),
        (Some("paper"), Some("this_computer"))
    );
    let s = feature(&t).slots();
    assert_eq!(
        (s.global.as_str(), s.this_computer.as_deref()),
        ("graphite", Some("paper")),
        "the global slot is left"
    );
    let r = ok(&t, "theme.set", json!({"scope": "global"})).await;
    assert_eq!(r["active"]["id"], "graphite");
    assert_eq!(r["active"]["scope"], "global");
    // without scope, the id goes to the active scope's slot
    ok(&t, "theme.set", json!({"id": "ember"})).await;
    let s = feature(&t).slots();
    assert_eq!(
        (s.global.as_str(), s.this_computer.as_deref()),
        ("ember", Some("paper"))
    );
    ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(
        active(&t).id,
        "paper",
        "switching scope keeps the slot's theme"
    );
    let text = std::fs::read_to_string(config_path(&t)).unwrap();
    let t = restart(t).await;
    assert_eq!(
        (active(&t).id.as_str(), active(&t).scope),
        ("paper", Scope::ThisComputer)
    );
    assert_eq!(feature(&t).slots().global, "ember");
    assert_eq!(
        std::fs::read_to_string(config_path(&t)).unwrap(),
        text,
        "a start writes nothing"
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn the_this_computer_slot_starts_as_a_copy_of_the_global_one() {
    let t = start("", &[]);
    ok(&t, "theme.set", json!({"id": "slate"})).await;
    let before = changed(&t);
    let r = ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(
        (r["active"]["id"].as_str(), r["active"]["scope"].as_str()),
        (Some("slate"), Some("this_computer"))
    );
    assert_eq!(feature(&t).slots().this_computer.as_deref(), Some("slate"));
    assert_eq!(changed(&t), before, "same theme: same section bytes");
    // later global changes do not reach it
    ok(
        &t,
        "theme.set",
        json!({"id": "midnight", "scope": "global"}),
    )
    .await;
    ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(active(&t).id, "slate");
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the section provider (called directly)

#[tokio::test]
async fn build_gives_the_section_fixture_of_the_effective_builtin() {
    let t = start("", &[]);
    assert_eq!(hex(&build(&t)), section_fixture("graphite"));
    for id in BUILTINS {
        ok(&t, "theme.set", json!({"id": id})).await;
        assert_eq!(hex(&build(&t)), section_fixture(id), "{id}");
        assert_eq!(feature(&t).section_bytes(), build(&t));
    }
    t.t.shutdown().await;
}

#[tokio::test]
async fn user_themes_travel_in_alt_by_id_and_the_ninth_is_left_out() {
    let ids = ["u9", "u1", "u5", "u3", "u7", "u2", "u8", "u4", "u6"];
    let users: Vec<(&str, Value)> = ids
        .iter()
        .map(|id| (*id, user_theme(id, "midnight")))
        .collect();
    let t = start("[theme]\nglobal = \"u5\"\n", &users);
    assert_eq!(active(&t).id, "u5");
    let by_id = |id: &str| resolved_user(&users.iter().find(|(i, _)| *i == id).unwrap().1);
    let alt: Vec<_> = ["u1", "u2", "u3", "u4", "u5", "u6", "u7", "u8"]
        .map(by_id)
        .into_iter()
        .collect();
    let refs: Vec<_> = alt.iter().collect();
    assert_eq!(build(&t), section::encode(&by_id("u5"), &refs));
    let list = ok(&t, "theme.list", json!({})).await;
    let infos: Vec<ThemeInfo> = serde_json::from_value(list["themes"].clone()).unwrap();
    let order: Vec<&str> = infos.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        order[5..],
        ["u1", "u2", "u3", "u4", "u5", "u6", "u7", "u8", "u9"]
    );
    for i in &infos {
        assert_eq!(i.on_keyboard, i.id != "u9", "{}", i.id);
        assert!(i.theme.is_some() && i.errors.is_empty());
    }
    // the ninth can still be the active theme: it is the section's top level
    ok(&t, "theme.set", json!({"id": "u9"})).await;
    assert_eq!(build(&t), section::encode(&by_id("u9"), &refs));
    // deleting one of the first eight moves the ninth into alt
    ok(&t, "theme.delete", json!({"id": "u2"})).await;
    let list = ok(&t, "theme.list", json!({})).await;
    let u9 = list["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "u9")
        .unwrap()
        .clone();
    assert_eq!(u9["on_keyboard"], true);
    t.t.shutdown().await;
}

#[tokio::test]
async fn changed_is_called_exactly_when_the_section_bytes_change() {
    let t = start_dusk();
    let files = tempfile::tempdir().unwrap();
    let mut n = 0;
    let mut expect = |t: &T, more: u64, what: &str| {
        n += more;
        assert_eq!(changed(t), n, "{what}");
    };
    ok(&t, "theme.set", json!({"id": "dusk"})).await;
    expect(&t, 0, "setting the effective theme again");
    ok(&t, "theme.set", json!({"id": "paper"})).await;
    expect(&t, 1, "set");
    ok(&t, "theme.set", json!({"scope": "global", "id": "paper"})).await;
    expect(&t, 0, "another scope, the same theme");
    let p = write(files.path(), "tide.json", &user_theme("tide", "slate"));
    ok(&t, "theme.import", json!({"path": p})).await;
    expect(&t, 1, "import (alt)");
    ok(&t, "theme.import", json!({"path": p, "replace": true})).await;
    expect(&t, 0, "an identical replacement");
    let mut tide2 = user_theme("tide", "ember");
    tide2["name"] = json!("Tide 2");
    let p2 = write(files.path(), "tide2.json", &tide2);
    ok(&t, "theme.import", json!({"path": p2, "replace": true})).await;
    expect(&t, 1, "a replacement");
    ok(&t, "theme.delete", json!({"id": "tide"})).await;
    expect(&t, 1, "delete (alt)");
    ok(&t, "theme.validate", json!({"source": dusk()})).await;
    ok(
        &t,
        "theme.export",
        json!({"id": "dusk", "path": files.path().join("x.json").display().to_string()}),
    )
    .await;
    expect(&t, 0, "validate, export");
    t.t.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_config_write_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let t = start_dusk();
    let mut rx = feature(&t).subscribe_notes();
    let before = (active(&t), feature(&t).slots(), build(&t));
    let dir = t.cfg_dir.path().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let e = call(&t, "theme.set", json!({"id": "paper"})).await;
    let e2 = call(&t, "theme.set", json!({"scope": "global"})).await;
    let pick = feature(&t)
        .pick_handler()
        .apply(&t.h, m80_proto::Value::text("paper"))
        .await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(e.unwrap_err().code, code::IO_ERROR);
    assert_eq!(e2.unwrap_err().code, code::IO_ERROR);
    assert_eq!(pick, Err(Rejection("could not save".into())));
    assert_eq!((active(&t), feature(&t).slots(), build(&t)), before);
    assert_eq!(changed(&t), 0);
    no_note(&mut rx);
    assert_eq!(
        std::fs::read_to_string(config_path(&t)).unwrap(),
        DUSK_CONFIG
    );
    t.t.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn an_unwritable_store_stores_and_deletes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let t = start_dusk();
    let files = tempfile::tempdir().unwrap();
    let p = write(files.path(), "tide.json", &user_theme("tide", "slate"));
    let mut rx = feature(&t).subscribe_notes();
    let store = t.store_dir.path().to_path_buf();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o500)).unwrap();
    let imp = call(&t, "theme.import", json!({"path": p})).await;
    let del = call(&t, "theme.delete", json!({"id": "dusk"})).await;
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(imp.unwrap_err().code, code::IO_ERROR);
    assert_eq!(del.unwrap_err().code, code::IO_ERROR);
    assert_eq!(active(&t).id, "dusk");
    assert_eq!(
        std::fs::read_to_string(config_path(&t)).unwrap(),
        DUSK_CONFIG,
        "slots not repointed"
    );
    let names: Vec<String> = std::fs::read_dir(&store)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["dusk.json"]);
    assert_eq!(changed(&t), 0);
    no_note(&mut rx);
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the profile part

fn archive_part() -> Value {
    let p = root().join("docs/contracts/profiles/fixtures/archive_example.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v["parts"]["theme"].clone()
}

#[tokio::test]
async fn export_gives_the_archive_example_part() {
    let t = start_dusk();
    let part = feature(&t)
        .section_provider()
        .export()
        .unwrap()
        .expect("a part");
    assert_eq!(part, archive_part());
    // the fresh state: global scope, the slot never used, no user theme
    let t2 = start("", &[]);
    assert_eq!(
        feature(&t2).section_provider().export().unwrap().unwrap(),
        json!({"scope": "global", "this_computer": null, "user_themes": []})
    );
    t.t.shutdown().await;
    t2.t.shutdown().await;
}

#[tokio::test]
async fn check_import_refuses_a_bad_part_and_changes_nothing() {
    let t = start("", &[]);
    let p = feature(&t).section_provider();
    p.check_import(None).unwrap();
    p.check_import(Some(&archive_part())).unwrap();
    let mut bad_theme = archive_part();
    let surface = bad_theme["user_themes"][0]["neutrals"]["surface"].clone();
    bad_theme["user_themes"][0]["neutrals"]["muted"] = surface;
    let mut unknown = archive_part();
    unknown["colour"] = json!(1);
    let mut scope = archive_part();
    scope["scope"] = json!("everywhere");
    let mut builtin = archive_part();
    builtin["user_themes"][0]["id"] = json!("graphite");
    let mut missing = archive_part();
    missing.as_object_mut().unwrap().remove("this_computer");
    let mut nameless = archive_part();
    nameless["this_computer"] = json!("nope");
    let mut structural = archive_part();
    structural["user_themes"][0]["accent"] = json!("#FFF");
    for (what, part, needle) in [
        ("an invalid user theme", bad_theme, "\"dusk\""),
        ("an unknown member", unknown, "colour"),
        ("a bad scope", scope, "scope"),
        ("a built-in id", builtin, "built-in"),
        ("a missing member", missing, "this_computer"),
        ("an unknown slot theme", nameless, "nope"),
        ("a malformed colour", structural, "accent"),
        ("not an object", json!([]), "object"),
    ] {
        let e = p.check_import(Some(&part)).unwrap_err();
        assert!(e.0.contains(needle), "{what}: {e}");
    }
    assert_eq!(active(&t).id, "graphite");
    assert_eq!(changed(&t), 0);
    assert!(std::fs::read_dir(t.store_dir.path())
        .unwrap()
        .next()
        .is_none());
    t.t.shutdown().await;
}

#[tokio::test]
async fn apply_import_of_the_part_then_of_none() {
    let t = start("", &[]);
    let p = feature(&t).section_provider();
    let mut rx = feature(&t).subscribe_notes();
    p.apply_import(Some(&archive_part())).unwrap();
    assert_eq!(active(&t).id, "dusk");
    assert_eq!(active(&t).scope, Scope::ThisComputer);
    let s = feature(&t).slots();
    assert_eq!(
        (s.global.as_str(), s.this_computer.as_deref()),
        ("graphite", Some("dusk"))
    );
    assert!(matches!(next_note(&mut rx).await, ThemeNote::Active(a) if a.id == "dusk"));
    assert!(matches!(next_note(&mut rx).await, ThemeNote::Themes(l) if l.len() == 6));
    assert_eq!(changed(&t), 1);
    assert_eq!(p.export().unwrap().unwrap(), archive_part(), "round trip");
    // no part: global scope, the slot cleared, user themes stay
    p.apply_import(None).unwrap();
    assert_eq!(
        (active(&t).id.as_str(), active(&t).scope),
        ("graphite", Scope::Global)
    );
    assert_eq!(feature(&t).slots().this_computer, None);
    assert!(matches!(next_note(&mut rx).await, ThemeNote::Active(a) if a.id == "graphite"));
    no_note(&mut rx);
    assert_eq!(changed(&t), 2);
    assert_eq!(
        p.export().unwrap().unwrap(),
        json!({"scope": "global", "this_computer": null, "user_themes": [dusk()]})
    );
    // persisted
    let t = restart(t).await;
    assert_eq!(active(&t).id, "graphite");
    assert_eq!(
        ok(&t, "theme.get", json!({"id": "dusk"})).await["source"],
        dusk()
    );
    // the slot is copied from global again when first used
    ok(&t, "theme.set", json!({"id": "ember"})).await;
    ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(active(&t).id, "ember");
    t.t.shutdown().await;
}

#[tokio::test]
async fn apply_import_replaces_same_id_themes_and_keeps_the_others() {
    let mut other = dusk();
    other["name"] = json!("Old Dusk");
    let t = start(
        "",
        &[("dusk", other), ("tide", user_theme("tide", "slate"))],
    );
    let mut part = archive_part();
    part["scope"] = json!("this_computer");
    part["this_computer"] = Value::Null;
    feature(&t)
        .section_provider()
        .apply_import(Some(&part))
        .unwrap();
    let g = ok(&t, "theme.get", json!({"id": "dusk"})).await;
    assert_eq!(g["theme"]["name"], "Dusk");
    assert_eq!(
        ok(&t, "theme.list", json!({})).await["themes"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    // this_computer scope with no slot: copied from global
    assert_eq!(
        feature(&t).slots().this_computer.as_deref(),
        Some("graphite")
    );
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// keyboard picks (the `theme` DeviceSettingHandler, apply called directly)

#[tokio::test]
async fn a_pick_acts_like_theme_set_on_the_active_scope() {
    let t = start_dusk();
    let h = feature(&t).pick_handler();
    let mut rx = feature(&t).subscribe_notes();
    // the settings-device fixture's value
    let fx: Value = serde_json::from_str(
        &std::fs::read_to_string(
            root().join("docs/contracts/settings-device/fixtures/changed_theme.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let picked = fx["payload"]["value"].as_str().unwrap();
    assert_eq!(picked, "paper");
    assert_eq!(h.apply(&t.h, m80_proto::Value::text(picked)).await, Ok(()));
    assert_eq!(
        serde_json::to_value(next_note(&mut rx).await).unwrap(),
        fixture("ipc_theme_notification.json")
    );
    let s = feature(&t).slots();
    assert_eq!(
        (s.scope, s.global.as_str(), s.this_computer.as_deref()),
        (Scope::ThisComputer, "graphite", Some("paper"))
    );
    assert_eq!(changed(&t), 1);
    assert_eq!(
        hex(&build(&t)),
        hex(&{
            let users = [resolved_user(&dusk())];
            let paper = resolved_user(&fixture("source_paper.json"));
            section::encode(&paper, &[&users[0]])
        })
    );
    assert!(std::fs::read_to_string(config_path(&t))
        .unwrap()
        .contains("local = \"paper\""));
    // the effective theme again: ok, nothing changes
    assert_eq!(h.apply(&t.h, m80_proto::Value::text("paper")).await, Ok(()));
    assert_eq!(changed(&t), 1);
    no_note(&mut rx);
    t.t.shutdown().await;
}

#[tokio::test]
async fn a_pick_is_rejected_with_the_contract_reasons_and_changes_nothing() {
    let mut broken = user_theme("broken", "graphite");
    broken["neutrals"]["muted"] = broken["neutrals"]["surface"].clone();
    let t = start(DUSK_CONFIG, &[("dusk", dusk()), ("broken", broken)]);
    let h = feature(&t).pick_handler();
    let mut rx = feature(&t).subscribe_notes();
    let before = (feature(&t).slots(), build(&t));
    for (value, reason) in [
        (m80_proto::Value::text("nope"), "unknown theme"),
        (m80_proto::Value::text("Graphite"), "unknown theme"),
        (m80_proto::Value::text("broken"), "theme needs fixing"),
        (m80_proto::Value::Integer(1), "unknown theme"),
        (m80_proto::Value::Null, "unknown theme"),
        (m80_proto::Value::Bytes(b"paper".to_vec()), "unknown theme"),
    ] {
        assert_eq!(
            h.apply(&t.h, value.clone()).await,
            Err(Rejection(reason.into())),
            "{value:?}"
        );
    }
    assert_eq!((feature(&t).slots(), build(&t)), before);
    assert_eq!(changed(&t), 0);
    no_note(&mut rx);
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// method errors and edge cases

#[tokio::test]
async fn set_errors() {
    let mut broken = user_theme("broken", "graphite");
    broken["neutrals"]["muted"] = broken["neutrals"]["surface"].clone();
    let t = start("", &[("broken", broken)]);
    for (params, key) in [
        (json!({}), "id"),
        (json!({"id": null, "scope": null}), "id"),
        (json!({"id": "nope"}), "id"),
        (json!({"id": 3}), "id"),
        (json!({"scope": "everywhere"}), "scope"),
        (json!({"id": "paper", "scope": 1}), "scope"),
    ] {
        let e = err(&t, "theme.set", params.clone()).await;
        assert_eq!(
            (e.code, data_key(&e)),
            (code::INVALID_PARAMS, key.into()),
            "{params}"
        );
    }
    let e = err(&t, "theme.set", json!({"id": "broken"})).await;
    let errors: Vec<Problem> = serde_json::from_value(e.data.unwrap()["errors"].clone()).unwrap();
    assert_eq!(errors.len(), 3);
    assert!(errors.iter().all(|p| p.rule == "muted-contrast"));
    assert_eq!(
        err(&t, "theme.set", json!([])).await.code,
        code::INVALID_PARAMS
    );
    assert_eq!(
        err(&t, "theme.get", json!({"id": "nope"}))
            .await
            .data
            .unwrap()["key"],
        "id"
    );
    assert_eq!(active(&t).id, "graphite");
    assert_eq!(changed(&t), 0);
    t.t.shutdown().await;
}

#[tokio::test]
async fn import_errors() {
    let t = start_dusk();
    let files = tempfile::tempdir().unwrap();
    let dir = files.path();
    let path_err = |e: &ErrorObject| (e.code, data_key(e));
    let rel = err(&t, "theme.import", json!({"path": "dusk.json"})).await;
    assert_eq!(path_err(&rel), (code::INVALID_PARAMS, "path".into()));
    let isdir = err(
        &t,
        "theme.import",
        json!({"path": dir.display().to_string()}),
    )
    .await;
    assert_eq!(path_err(&isdir), (code::INVALID_PARAMS, "path".into()));
    let big = dir.join("big.json");
    std::fs::write(&big, vec![b' '; 64 * 1024 + 1]).unwrap();
    let e = err(
        &t,
        "theme.import",
        json!({"path": big.display().to_string()}),
    )
    .await;
    assert_eq!(path_err(&e), (code::INVALID_PARAMS, "path".into()));
    let missing = err(
        &t,
        "theme.import",
        json!({"path": dir.join("nope.json").display().to_string()}),
    )
    .await;
    assert_eq!(missing.code, code::IO_ERROR);
    assert_eq!(
        path_err(&err(&t, "theme.import", json!({})).await),
        (code::INVALID_PARAMS, "path".into())
    );
    assert_eq!(
        path_err(&err(&t, "theme.import", json!({"path": "/x", "replace": "yes"})).await).1,
        "replace"
    );
    // problems in data.errors, exactly as theme.validate reports them
    let errors = |e: ErrorObject| -> Vec<Problem> {
        let d = e.data.unwrap();
        assert_eq!(d["key"], "path");
        serde_json::from_value(d["errors"].clone()).unwrap()
    };
    let bad_json = dir.join("bad.json");
    std::fs::write(&bad_json, "{\"format\": 1,").unwrap();
    let p = errors(
        err(
            &t,
            "theme.import",
            json!({"path": bad_json.display().to_string()}),
        )
        .await,
    );
    assert_eq!(
        (p.len(), p[0].rule.as_str(), p[0].keys.len()),
        (1, "source", 0)
    );
    let dup = dir.join("dup.json");
    let text = serde_json::to_string_pretty(&user_theme("dup", "slate")).unwrap();
    std::fs::write(
        &dup,
        text.replacen("\"accent\":", "\"accent\": \"#000000\", \"accent\":", 1),
    )
    .unwrap();
    let p = errors(
        err(
            &t,
            "theme.import",
            json!({"path": dup.display().to_string()}),
        )
        .await,
    );
    assert_eq!(
        p,
        [Problem {
            rule: "source".into(),
            keys: vec!["accent".into()],
            message: "accent: duplicate key".into()
        }]
    );
    for case in [
        "invalid_missing-key.json",
        "invalid_muted-contrast.json",
        "invalid_line-step.json",
    ] {
        let src = fixture(case)["source"].clone();
        let mut src = src;
        src["id"] = json!("case");
        let p = write(dir, "case.json", &src);
        let got = errors(err(&t, "theme.import", json!({"path": p})).await);
        let want: Vec<Problem> = serde_json::from_value(
            ok(&t, "theme.validate", json!({"source": src})).await["errors"].clone(),
        )
        .unwrap();
        assert_eq!(got, want, "{case}");
    }
    // an existing user theme without replace
    let p = write(dir, "dusk.json", &dusk());
    let e = err(&t, "theme.import", json!({"path": p})).await;
    assert_eq!(path_err(&e), (code::INVALID_PARAMS, "id".into()));
    assert_eq!(changed(&t), 0);
    let names: Vec<_> = std::fs::read_dir(t.store_dir.path()).unwrap().collect();
    assert_eq!(names.len(), 1, "nothing stored");
    // importing an exported file gives the same resolved theme
    let out = dir.join("export.json").display().to_string();
    ok(&t, "theme.export", json!({"id": "slate", "path": out})).await;
    let mut slate: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    slate["id"] = json!("my-slate");
    let p = write(dir, "my-slate.json", &slate);
    ok(&t, "theme.import", json!({"path": p})).await;
    let mine = ok(&t, "theme.get", json!({"id": "my-slate"})).await["theme"].clone();
    let mut want = fixture("resolved_slate.json");
    want["id"] = json!("my-slate");
    assert_eq!(mine, want);
    t.t.shutdown().await;
}

#[tokio::test]
async fn export_writes_the_stored_source_and_refuses_bad_targets() {
    let t = start_dusk();
    let files = tempfile::tempdir().unwrap();
    let dir = files.path();
    // a built-in exports as its design file, byte for byte
    let out = dir.join("paper.json");
    ok(
        &t,
        "theme.export",
        json!({"id": "paper", "path": out.display().to_string()}),
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(root().join("design/tokens/themes/paper.json")).unwrap()
    );
    let e = err(
        &t,
        "theme.export",
        json!({"id": "nope", "path": out.display().to_string()}),
    )
    .await;
    assert_eq!(data_key(&e), "id");
    let e = err(
        &t,
        "theme.export",
        json!({"id": "dusk", "path": "rel.json"}),
    )
    .await;
    assert_eq!(data_key(&e), "path");
    let e = err(
        &t,
        "theme.export",
        json!({"id": "dusk", "path": dir.display().to_string()}),
    )
    .await;
    assert_eq!(data_key(&e), "path");
    let e = err(
        &t,
        "theme.export",
        json!({"id": "dusk", "path": dir.join("no/such/x.json").display().to_string()}),
    )
    .await;
    assert_eq!(e.code, code::IO_ERROR);
    let names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["paper.json"], "no partial file");
    t.t.shutdown().await;
}

#[tokio::test]
async fn validate_never_fails_for_a_bad_theme() {
    let t = start("", &[]);
    let e = err(&t, "theme.validate", json!({})).await;
    assert_eq!(
        (e.code, data_key(&e)),
        (code::INVALID_PARAMS, "source".into())
    );
    for bad in [json!(null), json!([1]), json!("x"), json!(3)] {
        let r = ok(&t, "theme.validate", json!({"source": bad})).await;
        assert_eq!(
            r,
            json!({"valid": false, "theme": null, "errors": [{"rule": "source", "keys": [], "message": "a theme source is a JSON object"}]})
        );
    }
    let r = ok(
        &t,
        "theme.validate",
        json!({"source": fixture("invalid_missing-key.json")["source"]}),
    )
    .await;
    assert_eq!(
        r["errors"],
        json!([{"rule": "source", "keys": ["neutrals.bg"], "message": "neutrals.bg: missing"}])
    );
    // validation failures come with the resolved theme, for a preview
    let fx = fixture("invalid_hue-contrast.json");
    let r = ok(&t, "theme.validate", json!({"source": fx["source"]})).await;
    assert_eq!(
        (r["valid"].clone(), r["errors"].clone()),
        (json!(false), fx["findings"].clone())
    );
    assert_eq!(r["theme"]["id"], "graphite");
    assert_eq!(
        ok(&t, "theme.list", json!({})).await["themes"]
            .as_array()
            .unwrap()
            .len(),
        5,
        "stores nothing"
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn a_stored_theme_that_fails_the_rules_is_listed_with_its_errors() {
    let mut broken = user_theme("broken", "graphite");
    broken["neutrals"]["muted"] = broken["neutrals"]["surface"].clone();
    let t = start(
        "[theme]\nglobal = \"broken\"\n",
        &[("broken", broken.clone()), ("dusk", dusk())],
    );
    // a slot naming it: graphite is in effect
    assert_eq!(active(&t).id, "graphite");
    assert_eq!(
        hex(&build(&t)[..]),
        hex(&{
            let g = resolved_user(&fixture("source_graphite.json"));
            let d = resolved_user(&dusk());
            section::encode(&g, &[&d])
        }),
        "an invalid theme is not in alt"
    );
    let l = ok(&t, "theme.list", json!({})).await;
    let b = l["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "broken")
        .unwrap()
        .clone();
    assert_eq!(
        (
            b["theme"].clone(),
            b["on_keyboard"].clone(),
            b["name"].clone()
        ),
        (Value::Null, json!(false), json!("User broken"))
    );
    assert_eq!(b["errors"].as_array().unwrap().len(), 3);
    let g = ok(&t, "theme.get", json!({"id": "broken"})).await;
    assert_eq!(
        (g["source"].clone(), g["theme"].clone()),
        (broken, Value::Null)
    );
    assert_eq!(g["active"]["id"], "graphite");
    // replacing it with a valid source makes it the effective theme again
    let files = tempfile::tempdir().unwrap();
    let p = write(files.path(), "fixed.json", &user_theme("broken", "ember"));
    let mut rx = feature(&t).subscribe_notes();
    ok(&t, "theme.import", json!({"path": p, "replace": true})).await;
    assert!(matches!(next_note(&mut rx).await, ThemeNote::Active(a) if a.id == "broken"));
    assert!(matches!(next_note(&mut rx).await, ThemeNote::Themes(_)));
    // an unreadable file and one whose id is not its file name: listed, never used
    std::fs::write(t.store_dir.path().join("junk.json"), "not json").unwrap();
    std::fs::write(
        t.store_dir.path().join("other.json"),
        serde_json::to_string(&user_theme("tide", "slate")).unwrap(),
    )
    .unwrap();
    let t = restart(t).await;
    let l = ok(&t, "theme.list", json!({})).await;
    for id in ["junk", "other"] {
        let i = l["themes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .unwrap()
            .clone();
        assert_eq!(
            (i["theme"].clone(), i["on_keyboard"].clone()),
            (Value::Null, json!(false)),
            "{id}"
        );
        assert_eq!(i["errors"][0]["rule"], "source", "{id}");
    }
    let e = err(&t, "theme.set", json!({"id": "junk"})).await;
    assert_eq!(data_key(&e), "id");
    assert!(e.data.unwrap()["errors"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));
    t.t.shutdown().await;
}
