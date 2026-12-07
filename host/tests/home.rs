//! home: the m80d feature against m80-sim (`docs/contracts/home/README.md` "Acceptance tests",
//! service), loading the contract's fixtures (`docs/contracts/home/fixtures/`):
//!
//! * `home.cbor`: the provider's `build()` byte for byte against `section_*.json`, `changed("home")`
//!   exactly when those bytes change, and the section on the simulated keyboard after the profile
//!   sync;
//! * IPC: every `ipc_home_*.json`, the `home` notification on subscribe and on change only, a failed
//!   config write;
//! * `[home]`: refused at load naming the member, the defaults when it was not validated, kept across
//!   a restart;
//! * the profile part through `profile.export` / `profile.import`;
//! * the seam H2 (`layout(h)`) with its consumers: the sound switches, every change, media-host's
//!   `media.get` `enabled`.
//!
//! Every test service reads nothing that plays on this computer: the harness sets `[media] source =
//! "none"`, and the services configured by hand here say so too.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::{Harness, Private};
use m80_ipc::rpc::{code, ErrorObject};
use m80_sim::chan::profile as simprofile;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::home::{layout, HomeFeature, HomeLayout, Widget};
use m80d::features::profile::sections;
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister, WithoutFeatures};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout, Instant};

const MS: fn(u64) -> Duration = Duration::from_millis;
/// This computer's host id in the tests that sync a profile.
const WORK: &str = "000102030405060708090a0b0c0d0e0f";
/// Generous: the machine running the suite is loaded.
const PATIENCE: Duration = Duration::from_secs(120);

// ---------------------------------------------------------------------------------------------
// fixtures and helpers

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/home/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// `cbor_hex` of a `section_*.json` as bytes.
fn section_fixture(name: &str) -> Vec<u8> {
    m80_proto::from_hex(fixture(name)["cbor_hex"].as_str().unwrap()).unwrap()
}

/// The `home.set` params that give a section fixture's `decoded` layout.
fn params_of_section(name: &str) -> Value {
    let d = fixture(name)["decoded"].clone();
    json!({"media": d["media"], "widgets": d["widgets"]})
}

async fn call(t: &Harness, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &Harness) -> Value {
    m80d::ipc::dispatch(&t.h, "home.get", None).await.unwrap()
}

fn home(t: &Harness) -> &HomeFeature {
    t.h.feature::<HomeFeature>().unwrap()
}

/// `home.cbor` as the registered provider builds it now.
fn built(t: &Harness) -> Vec<u8> {
    home(t)
        .section_provider()
        .build()
        .unwrap()
        .expect("always a section")
        .bytes
}

fn home_changes(t: &Harness) -> u64 {
    sections(&t.h).unwrap().changed_count("home")
}

fn strip(keys: [&str; 3]) -> Widget {
    Widget {
        kind: "stats".into(),
        keys: keys.iter().map(|k| (*k).to_string()).collect(),
    }
}

/// Subscribes to topic `home` as the IPC server does for a connection.
fn subscribe(t: &Harness) -> (mpsc::Receiver<String>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel(64);
    let task = m80d::Feature::subscribe(home(t), &t.h, "home", tx).expect("topic home");
    (rx, task)
}

/// The next `home` notification's params.
async fn next_note(rx: &mut mpsc::Receiver<String>) -> Value {
    let line = timeout(PATIENCE, rx.recv())
        .await
        .expect("a home notification")
        .expect("open");
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["method"], "home", "{v}");
    v["params"].clone()
}

/// Nothing more arrives for a while.
async fn no_note(rx: &mut mpsc::Receiver<String>) {
    if let Ok(Some(line)) = timeout(MS(500), rx.recv()).await {
        panic!("unexpected notification {line}");
    }
}

/// The error a fixture names: code, message and data.
fn assert_fixture_error(e: &ErrorObject, f: &Value) {
    let want = &f["error"];
    assert_eq!(e.code, want["code"].as_i64().unwrap(), "{e:?}");
    assert_eq!(e.message, want["message"].as_str().unwrap(), "{e:?}");
    assert_eq!(e.data.as_ref(), Some(&want["data"]), "{e:?}");
}

/// A service on the config file `config_path`, against m80-sim (with its profile channel when
/// `profile_channel`).
fn service_at(config_path: &Path, profile_channel: bool) -> Harness {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    if profile_channel {
        simprofile::start(&sim);
    }
    let mut config = Config::load(config_path).unwrap();
    // never what plays on this computer (the harness adds it too; said here for the file's sake)
    config.features.entry("media".into()).or_insert_with(|| {
        Config::parse("[media]\nsource = \"none\"\n", "test")
            .unwrap()
            .features["media"]
            .clone()
    });
    let store = tempfile::tempdir().unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let private = Private::new();
    let service = common::service(
        ServiceOptions {
            config,
            config_path: config_path.to_path_buf(),
            connector: sim.connector(),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: Extensions::default(),
        },
        &private,
    );
    let h = service.handle();
    Harness {
        sim,
        service: Some(service),
        h,
        sd,
        store,
        private,
    }
}

/// A config directory with `text` as config.toml (plus `[media] source = "none"`).
fn config_dir(text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, format!("{text}\n[media]\nsource = \"none\"\n")).unwrap();
    (dir, path)
}

/// Waits until `pred` holds, polling.
async fn until(what: &str, mut pred: impl FnMut() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !pred() {
        assert!(Instant::now() < end, "timed out waiting for: {what}");
        sleep(MS(20)).await;
    }
}

// ---------------------------------------------------------------------------------------------
// IPC

/// Every `ipc_home_*.json`, in the order the fixtures tell their story: the defaults, one strip,
/// media off, the two refusals (which change nothing).
#[tokio::test]
async fn ipc_answers_as_the_fixtures_say() {
    let t = common::start(|_| {}, |_| {});
    assert_eq!(
        get(&t).await,
        fixture("ipc_home_get_default.json")["result"]
    );

    let f = fixture("ipc_home_set.json");
    assert_eq!(
        call(&t, "home.set", f["params"].clone()).await.unwrap(),
        f["result"]
    );
    assert_eq!(get(&t).await, fixture("ipc_home_get.json")["result"]);

    let f = fixture("ipc_home_set_media_off.json");
    let off = call(&t, "home.set", f["params"].clone()).await.unwrap();
    assert_eq!(off, f["result"]);

    for name in [
        "ipc_home_set_error_key.json",
        "ipc_home_set_error_count.json",
    ] {
        let f = fixture(name);
        let e = call(&t, "home.set", f["params"].clone()).await.unwrap_err();
        assert_fixture_error(&e, &f);
        assert_eq!(get(&t).await, off, "{name}: nothing changed");
    }
    t.shutdown().await;
}

/// The other refusals of ipc.md "Errors", each naming its member; an older client's `clock_12h`
/// is accepted and ignored.
#[tokio::test]
async fn every_refusal_names_the_member_and_clock_12h_is_ignored() {
    let t = common::start(|_| {}, |_| {});
    let ok = json!({"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]});
    for (params, key) in [
        (Value::Null, "params"),
        (json!({}), "params"),
        (json!({"zzz": true}), "params"),
        (json!([true]), "params"),
        (json!({"media": "off"}), "media"),
        (json!({"sound": 0}), "sound"),
        (json!({"sound_level": null}), "sound_level"),
        (json!({"widgets": "cpu"}), "widgets"),
        (
            json!({"widgets": [ok, {"kind": "timer", "keys": ["cpu", "mem", "gpu"]}]}),
            "widgets[1].kind",
        ),
        (
            json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem"]}]}),
            "widgets[0].keys",
        ),
        (
            json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem", "net"]}]}),
            "widgets[0].keys[2]",
        ),
        (
            json!({"widgets": [ok, ok, {"kind": "stats", "keys": [1, "mem", "gpu"]}]}),
            "widgets[2].keys[0]",
        ),
    ] {
        let e = call(&t, "home.set", params.clone()).await.unwrap_err();
        assert_eq!(e.code, code::INVALID_PARAMS, "{params}: {e:?}");
        assert_eq!(e.data, Some(json!({"key": key})), "{params}: {e:?}");
    }
    let (mut rx, task) = subscribe(&t);
    next_note(&mut rx).await;
    let r = call(&t, "home.set", json!({"clock_12h": true}))
        .await
        .unwrap();
    assert_eq!(r, fixture("ipc_home_get_default.json")["result"]);
    no_note(&mut rx).await;
    task.abort();
    t.shutdown().await;
}

/// `home` is sent on subscribe and on every change, never for a set that changes nothing.
#[tokio::test]
async fn notifications_on_subscribe_and_on_change_only() {
    let t = common::start(|_| {}, |_| {});
    let (mut rx, task) = subscribe(&t);
    assert_eq!(
        next_note(&mut rx).await,
        fixture("ipc_home_get_default.json")["result"]
    );

    let f = fixture("ipc_home_set.json");
    call(&t, "home.set", f["params"].clone()).await.unwrap();
    assert_eq!(
        next_note(&mut rx).await,
        fixture("ipc_home_notification.json")
    );

    // the same values again: nothing
    call(&t, "home.set", f["params"].clone()).await.unwrap();
    call(&t, "home.set", json!({"media": true, "sound": true}))
        .await
        .unwrap();
    no_note(&mut rx).await;

    // a refusal: nothing
    let e = fixture("ipc_home_set_error_count.json");
    call(&t, "home.set", e["params"].clone()).await.unwrap_err();
    no_note(&mut rx).await;

    let n = next_note_after(&t, &mut rx, json!({"sound_level": false})).await;
    assert_eq!(n["sound_level"], false);
    assert_eq!(n["widgets"], f["result"]["widgets"], "the whole Home");

    // a second subscriber gets the current value at once
    let (mut rx2, task2) = subscribe(&t);
    assert_eq!(next_note(&mut rx2).await, n);
    task.abort();
    task2.abort();
    t.shutdown().await;
}

async fn next_note_after(t: &Harness, rx: &mut mpsc::Receiver<String>, params: Value) -> Value {
    let r = call(t, "home.set", params).await.unwrap();
    let n = next_note(rx).await;
    assert_eq!(n, r, "the notification carries the result");
    n
}

/// A failed config write: `-32004`, nothing changed, no notification, no `changed`.
#[tokio::test]
async fn a_failed_config_write_changes_nothing() {
    let t = common::start(|_| {}, |_| {});
    call(
        &t,
        "home.set",
        json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]}]}),
    )
    .await
    .unwrap();
    let before = get(&t).await;
    let bytes = built(&t);
    let changes = home_changes(&t);
    let mut watch = layout(&t.h).unwrap();
    let (mut rx, task) = subscribe(&t);
    next_note(&mut rx).await;

    // the service's config file can no longer be rewritten
    let path = t.private.config_path();
    std::fs::write(&path, "not toml [").unwrap();
    for params in [
        json!({"media": false}),
        json!({"widgets": []}),
        json!({"sound": false}),
    ] {
        let e = call(&t, "home.set", params.clone()).await.unwrap_err();
        assert_eq!(e.code, code::IO_ERROR, "{params}: {e:?}");
    }
    assert_eq!(get(&t).await, before);
    assert_eq!(built(&t), bytes);
    assert_eq!(home_changes(&t), changes);
    assert!(!watch.has_changed().unwrap(), "layout(h) not woken");
    no_note(&mut rx).await;
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "not toml [",
        "file left alone"
    );

    // a writable file again: the change goes through
    std::fs::write(&path, "").unwrap();
    call(&t, "home.set", json!({"media": false})).await.unwrap();
    assert_eq!(next_note(&mut rx).await["media"], false);
    assert!(!watch.borrow_and_update().media);
    task.abort();
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// home.cbor

/// `build()` gives each section fixture's bytes; `changed("home")` exactly when they change (not
/// for the sound switches, an identical layout or a refusal).
#[tokio::test]
async fn the_section_is_built_byte_for_byte_and_changed_only_when_its_bytes_change() {
    let t = common::start(|_| {}, |_| {});
    assert!(
        sections(&t.h).unwrap().names().contains(&"home"),
        "registered at start"
    );
    assert_eq!(home(&t).section_provider().max_bytes(), 1024);
    assert_eq!(built(&t), section_fixture("section_default.json"));
    assert_eq!(home_changes(&t), 0);

    call(&t, "home.set", params_of_section("section_strip.json"))
        .await
        .unwrap();
    assert_eq!(built(&t), section_fixture("section_strip.json"));
    assert_eq!(home_changes(&t), 1);

    // the same layout, the sound switches, an older client's clock_12h, a refusal: same bytes, no changed
    call(&t, "home.set", params_of_section("section_strip.json"))
        .await
        .unwrap();
    call(&t, "home.set", json!({"sound": false})).await.unwrap();
    call(&t, "home.set", json!({"sound_level": false, "sound": true}))
        .await
        .unwrap();
    call(&t, "home.set", json!({"clock_12h": true}))
        .await
        .unwrap();
    call(&t, "home.set", json!({"media": false, "widgets": 3}))
        .await
        .unwrap_err();
    assert_eq!(built(&t), section_fixture("section_strip.json"));
    assert_eq!(home_changes(&t), 1);

    call(
        &t,
        "home.set",
        params_of_section("section_three_strips.json"),
    )
    .await
    .unwrap();
    assert_eq!(built(&t), section_fixture("section_three_strips.json"));
    assert_eq!(home_changes(&t), 2);

    call(&t, "home.set", json!({"media": true, "widgets": []}))
        .await
        .unwrap();
    assert_eq!(built(&t), section_fixture("section_default.json"));
    assert_eq!(home_changes(&t), 3);
    t.shutdown().await;
}

/// `home.cbor` reaches the keyboard as a section of this computer's profile: the default section
/// after the first sync, the new bytes after a change (no method waits for the device).
#[tokio::test]
async fn the_section_reaches_the_keyboard_with_the_profile_sync() {
    let (_dir, path) = config_dir(&format!(
        "[link]\nhost_id = \"{WORK}\"\nhost_name = \"test-mac\"\n\n[profile]\nname = \"Work Mac\"\n"
    ));
    let t = service_at(&path, true);
    t.linked(1).await;
    let device = t.sim.root().join(format!("hosts/{WORK}/home.cbor"));
    let on_device = || std::fs::read(&device).ok();
    let want = section_fixture("section_default.json");
    until("the default home.cbor on the keyboard", || {
        on_device().as_ref() == Some(&want)
    })
    .await;

    call(
        &t,
        "home.set",
        params_of_section("section_three_strips.json"),
    )
    .await
    .unwrap();
    let want = section_fixture("section_three_strips.json");
    until("the three strips on the keyboard", || {
        on_device().as_ref() == Some(&want)
    })
    .await;
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// [home]

/// `[home]` with an unknown key, `media = 1`, a fourth widget, an unknown stat key: reported at
/// load naming the member (the service does not start with it); a service built from such a
/// configuration without validation uses the defaults.
#[tokio::test]
async fn an_invalid_section_is_reported_at_load_and_the_defaults_are_used() {
    let toml_strip = "{ kind = \"stats\", keys = [\"cpu\", \"mem\", \"cpu_temp\"] }";
    let json_strip = json!({"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]});
    for (text, section, names) in [
        (
            "[home]\nzzz = true\n".to_string(),
            json!({"zzz": true}),
            "zzz",
        ),
        (
            "[home]\nmedia = 1\n".to_string(),
            json!({"media": 1}),
            "media",
        ),
        (
            format!("[home]\nwidgets = [{toml_strip}, {toml_strip}, {toml_strip}, {toml_strip}]\n"),
            json!({"widgets": [json_strip, json_strip, json_strip, json_strip]}),
            "at most 3 widgets",
        ),
        (
            "[home]\nwidgets = [ { kind = \"stats\", keys = [\"cpu\", \"npu\", \"mem\"] } ]\n"
                .to_string(),
            json!({"widgets": [{"kind": "stats", "keys": ["cpu", "npu", "mem"]}]}),
            "widgets[0].keys[1]",
        ),
    ] {
        let e = Config::parse(&text, "config.toml").unwrap_err().to_string();
        assert!(e.contains("[home]") && e.contains(names), "{text}: {e}");
        let (_dir, path) = config_dir(&text);
        let f = Config::load_located(&path).unwrap_err();
        assert!(f.message.contains("[home]"), "{}", f.message);

        // built from a configuration that was not validated: the defaults
        let t = common::start(
            |_| {},
            move |c| {
                c.features
                    .insert("home".into(), serde_json::from_value(section).unwrap());
            },
        );
        assert_eq!(
            get(&t).await,
            fixture("ipc_home_get_default.json")["result"],
            "{text}"
        );
        assert_eq!(*layout(&t.h).unwrap().borrow(), HomeLayout::default());
        assert_eq!(built(&t), section_fixture("section_default.json"));
        t.shutdown().await;
    }
}

/// The state is persisted in `[home]` (every key written, an older `clock_12h` dropped, the rest of
/// the file kept) and a restarted service has it.
#[tokio::test]
async fn a_restart_keeps_the_state() {
    let (_dir, path) = config_dir("[link]\nhost_name = \"test-mac\"\n\n[home]\nclock_12h = true\n");
    let t = service_at(&path, false);
    assert_eq!(
        get(&t).await,
        fixture("ipc_home_get_default.json")["result"]
    );
    let set = json!({
        "media": false,
        "widgets": [{"kind": "stats", "keys": ["gpu", "gpu_mem", "gpu_temp"]},
                    {"kind": "stats", "keys": ["cpu", "cpu", "mem"]}],
        "sound_level": false
    });
    let after = call(&t, "home.set", set).await.unwrap();
    t.shutdown().await;

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("host_name = \"test-mac\""), "{text}");
    assert!(!text.contains("clock_12h"), "{text}");
    for k in ["media = false", "sound = true", "sound_level = false"] {
        assert!(text.contains(k), "{k}: {text}");
    }
    let t = service_at(&path, false);
    assert_eq!(get(&t).await, after);
    let l = layout(&t.h).unwrap().borrow().clone();
    assert_eq!(
        l,
        HomeLayout {
            media: false,
            widgets: vec![
                strip(["gpu", "gpu_mem", "gpu_temp"]),
                strip(["cpu", "cpu", "mem"])
            ],
            sound: true,
            sound_level: false,
        }
    );
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the profile part

/// `profile.export` carries the state as the `home` part (none for the defaults); `profile.import`
/// refuses an invalid part naming it (and the member) and changes nothing; an archive without the
/// part resets to the defaults.
#[tokio::test]
async fn the_profile_part_round_trips_and_refuses_naming_it() {
    let (dir, path) = config_dir("[profile]\nname = \"Work Mac\"\n");
    let t = service_at(&path, false);
    let archive = |name: &str| dir.path().join(name).display().to_string();
    let export = |name: &str| {
        let p = archive(name);
        let t = &t;
        async move {
            call(t, "profile.export", json!({"path": p})).await.unwrap();
            serde_json::from_slice::<Value>(&std::fs::read(&p).unwrap()).unwrap()
        }
    };

    let a = export("defaults.m80profile").await;
    assert!(
        a["parts"].get("home").is_none(),
        "the defaults: no part: {}",
        a["parts"]
    );

    let state = call(
        &t,
        "home.set",
        json!({"media": false, "sound": false,
               "widgets": [{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]}]}),
    )
    .await
    .unwrap();
    let a = export("work.m80profile").await;
    assert_eq!(
        a["parts"]["home"],
        json!({"media": false, "sound": false, "sound_level": true,
               "widgets": [{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]}]})
    );

    // something else, then the archive back: the state, notified and changed as any change
    call(
        &t,
        "home.set",
        json!({"media": true, "widgets": [], "sound": true}),
    )
    .await
    .unwrap();
    let (mut rx, task) = subscribe(&t);
    next_note(&mut rx).await;
    let changes = home_changes(&t);
    let r = call(
        &t,
        "profile.import",
        json!({"path": archive("work.m80profile"), "replace": true}),
    )
    .await
    .unwrap();
    assert!(
        r["parts"].as_array().unwrap().contains(&json!("home")),
        "{r}"
    );
    assert_eq!(get(&t).await, state);
    assert_eq!(next_note(&mut rx).await, state);
    assert_eq!(home_changes(&t), changes + 1);

    // an invalid part: refused naming the part and the member, nothing changed
    for (bad_part, member) in [
        (
            json!({"widgets": [{"kind": "stats", "keys": ["cpu", "fan", "mem"]}]}),
            "widgets[0].keys[1]",
        ),
        (json!({"media": "no"}), "media"),
        (json!([]), "not a JSON object"),
    ] {
        let mut bad = a.clone();
        bad["parts"]["home"] = bad_part;
        let p = archive("bad.m80profile");
        std::fs::write(&p, serde_json::to_vec(&bad).unwrap()).unwrap();
        let e = call(&t, "profile.import", json!({"path": p, "replace": true}))
            .await
            .unwrap_err();
        assert_eq!(e.code, code::INVALID_PARAMS, "{e:?}");
        let errors = e.data.as_ref().unwrap()["errors"]
            .as_array()
            .unwrap()
            .clone();
        let home_err = errors
            .iter()
            .find(|x| x["part"] == "home")
            .unwrap_or_else(|| panic!("{e:?}"));
        assert!(
            home_err["message"].as_str().unwrap().contains(member),
            "{home_err}"
        );
        assert_eq!(get(&t).await, state);
        assert_eq!(home_changes(&t), changes + 1);
    }
    no_note(&mut rx).await;

    // an archive without the part: the defaults
    let mut none = a.clone();
    none["parts"].as_object_mut().unwrap().remove("home");
    let p = archive("none.m80profile");
    std::fs::write(&p, serde_json::to_vec(&none).unwrap()).unwrap();
    call(&t, "profile.import", json!({"path": p, "replace": true}))
        .await
        .unwrap();
    assert_eq!(
        get(&t).await,
        fixture("ipc_home_get_default.json")["result"]
    );
    assert_eq!(*layout(&t.h).unwrap().borrow(), HomeLayout::default());
    task.abort();
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the seam H2 and its consumers

/// The layout seam (`docs/contracts/home/README.md` "Seams" H2), as media-host reaches it: through
/// the service handle; the defaults with no `[home]` section; None without the home feature.
#[tokio::test]
async fn home_layout_seam_is_reachable_through_the_handle() {
    let t = common::start(|_| {}, |_| {});
    let rx = layout(&t.h).expect("the home feature is registered");
    assert_eq!(*rx.borrow(), HomeLayout::default());
    assert!(rx.borrow().media, "media is on by default");
    assert!(rx.borrow().sound && rx.borrow().sound_level, "sound too");
    t.shutdown().await;

    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["home"]));
    let t = common::start_ext(|_| {}, |_| {}, ext);
    assert!(layout(&t.h).is_none());
    t.shutdown().await;
}

/// `layout(h)` receives every change; `stat_keys()` of the strips `[cpu, mem, cpu_temp]`,
/// `[mem, cpu, gpu]` is `[cpu, mem, cpu_temp, gpu]`.
#[tokio::test]
async fn layout_receives_every_change() {
    let t = common::start(|_| {}, |_| {});
    let mut rx = layout(&t.h).unwrap();
    let steps = [
        json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]}]}),
        json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]},
                           {"kind": "stats", "keys": ["mem", "cpu", "gpu"]}]}),
        json!({"media": false}),
        json!({"sound_level": false}),
        json!({"media": true, "sound": false}),
    ];
    for p in steps {
        let r = call(&t, "home.set", p.clone()).await.unwrap();
        timeout(PATIENCE, rx.changed())
            .await
            .expect("woken")
            .unwrap();
        let l = rx.borrow_and_update().clone();
        assert_eq!(
            (
                json!(l.media),
                json!(l.sound),
                json!(l.sound_level),
                json!(l.widgets)
            ),
            (
                r["media"].clone(),
                r["sound"].clone(),
                r["sound_level"].clone(),
                r["widgets"].clone()
            ),
            "{p}"
        );
    }
    let l = rx.borrow().clone();
    assert_eq!(l.stat_keys(), ["cpu", "mem", "cpu_temp", "gpu"]);
    // a set that changes nothing does not wake it
    call(&t, "home.set", json!({"media": true})).await.unwrap();
    assert!(!rx.has_changed().unwrap());
    t.shutdown().await;
}

/// `home.set {"sound": false}` notifies `home` and `layout(h)` with `sound` false; `home.cbor`'s
/// bytes do not change (the sound switches reach the keyboard over channel 9).
#[tokio::test]
async fn the_sound_switches_are_notified_but_not_in_home_cbor() {
    let t = common::start(|_| {}, |_| {});
    let mut rx = layout(&t.h).unwrap();
    let (mut notes, task) = subscribe(&t);
    next_note(&mut notes).await;
    let bytes = built(&t);
    let changes = home_changes(&t);

    let r = call(&t, "home.set", json!({"sound": false})).await.unwrap();
    assert_eq!(r["sound"], false);
    assert_eq!(next_note(&mut notes).await["sound"], false);
    timeout(PATIENCE, rx.changed()).await.unwrap().unwrap();
    assert!(!rx.borrow_and_update().sound);

    let r = call(&t, "home.set", json!({"sound_level": false}))
        .await
        .unwrap();
    assert_eq!(
        (r["sound"].clone(), r["sound_level"].clone()),
        (json!(false), json!(false))
    );
    assert_eq!(next_note(&mut notes).await["sound_level"], false);
    timeout(PATIENCE, rx.changed()).await.unwrap().unwrap();
    assert!(!rx.borrow_and_update().sound_level);

    assert_eq!(built(&t), bytes);
    assert_eq!(home_changes(&t), changes);
    task.abort();
    t.shutdown().await;
}

/// media-host follows Home's media through the real seam: `home.set {"media": false}` →
/// `media.get` `enabled` false, and back (media contract "Privacy").
#[tokio::test]
async fn media_follows_the_home_media_switch() {
    let t = common::start(|_| {}, |_| {});
    let enabled = || async {
        m80d::ipc::dispatch(&t.h, "media.get", None).await.unwrap()["enabled"]
            .as_bool()
            .unwrap()
    };
    assert!(enabled().await);
    call(&t, "home.set", json!({"media": false})).await.unwrap();
    let end = Instant::now() + PATIENCE;
    while enabled().await {
        assert!(Instant::now() < end, "media.get enabled stays true");
        sleep(MS(20)).await;
    }
    call(&t, "home.set", json!({"media": true})).await.unwrap();
    let end = Instant::now() + PATIENCE;
    while !enabled().await {
        assert!(Instant::now() < end, "media.get enabled stays false");
        sleep(MS(20)).await;
    }
    t.shutdown().await;
}
