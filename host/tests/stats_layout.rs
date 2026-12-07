//! stats — the gaps1 rows of the service (`docs/contracts/gaps1/README.md` "Rows 10 and 11"; acceptance
//! tests "gaps1-stats-host") and the problem `stats.disabled` (`docs/contracts/lifecycle/README.md`
//! "Problem ids"): m80d against m80-sim, loading the gaps1 fixtures (`ipc_stats_layout_*`,
//! `stats_section_*`, `archive_part_stats.json`) and the lifecycle problem example.
//!
//! * `stats.layout.get` / `.set`, their errors, all or nothing; persistence in `[stats_layout]`
//!   (other sections and comments kept), across a restart.
//! * The section provider `stats`: registered at start, `build()` byte for byte the example for that
//!   layout and `Ok(None)` for the default; `changed("stats")` on a change only.
//! * The profile part: export / import round trip, an archive without the part resets.
//! * With the real profile feature and m80-sim: `stats.cbor` on the sim's card, removed again for the
//!   default layout.
//! * The cadence stays the device's: `Sim::subscribe(2000)` → `status.stats_stream.interval_ms`.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::service::Severity;
use m80_ipc::api::stats::{StatId, StatsLayout};
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::chan::profile::HostId;
use m80_proto::from_hex;
use m80_sim::chan::profile as simprofile;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::lifecycle::problems;
use m80d::features::profile::{sections, ProfileFeature};
use m80d::features::stats::StatsFeature;
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::time::timeout;

const S: fn(u64) -> Duration = Duration::from_secs;

/// The host id the profile tests use (`docs/contracts/profiles/fixtures/`).
const WORK: &str = "000102030405060708090a0b0c0d0e0f";

// ---------------------------------------------------------------------------------------------
// fixtures

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(rel: &str) -> Value {
    let p = repo().join(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn fixture(name: &str) -> Value {
    read_json(&format!("docs/contracts/gaps1/fixtures/{name}"))
}

fn cbor_of(name: &str) -> Vec<u8> {
    from_hex(fixture(name)["cbor_hex"].as_str().unwrap()).unwrap()
}

fn example() -> StatsLayout {
    StatsLayout {
        shown: vec![StatId::Mem, StatId::Cpu, StatId::Net, StatId::GpuTemp],
        interval_ms: 2000,
    }
}

// ---------------------------------------------------------------------------------------------
// harness

struct T {
    t: Harness,
    cfg_dir: TempDir,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

impl T {
    fn config_path(&self) -> PathBuf {
        self.cfg_dir.path().join("config.toml")
    }

    fn config_text(&self) -> String {
        std::fs::read_to_string(self.config_path()).unwrap_or_default()
    }

    fn feature(&self) -> &StatsFeature {
        self.h.feature::<StatsFeature>().unwrap()
    }

    fn changed(&self) -> u64 {
        sections(&self.h).unwrap().changed_count("stats")
    }

    async fn shutdown(self) {
        self.t.shutdown().await;
    }
}

/// Sim + service with `config` as the initial config.toml (in a temp dir of its own); `sim` sets
/// the simulator up before the service links.
fn start_in(cfg_dir: TempDir, config: Option<&str>, sim: impl FnOnce(&Sim)) -> T {
    let path = cfg_dir.path().join("config.toml");
    if let Some(text) = config {
        std::fs::write(&path, text).unwrap();
    }
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let s = Sim::new(SimConfig::new(sd.path())).unwrap();
    sim(&s);
    let mut cfg = Config::load(&path).unwrap_or_default();
    cfg.plugins.store_dir = store.path().display().to_string();
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config: cfg,
            config_path: path,
            connector: s.connector(),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: Extensions::default(),
        },
        &private,
    );
    let h = service.handle();
    T {
        t: Harness {
            sim: s,
            service: Some(service),
            h,
            sd,
            store,
            private,
        },
        cfg_dir,
    }
}

fn start(config: &str) -> T {
    start_in(tempfile::tempdir().unwrap(), Some(config), |_| {})
}

async fn call(t: &T, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &T) -> Value {
    call(t, "stats.layout.get", json!({})).await.unwrap()
}

/// A file of a host's profile on the sim's card (`hosts/<id>/<file>`).
fn device_file(t: &T, file: &str) -> Option<Vec<u8>> {
    std::fs::read(t.sim.root().join(format!("hosts/{WORK}/{file}"))).ok()
}

/// Waits (bounded) until the profile is synced and the sim's card holds `want` as `stats.cbor`.
async fn card_holds(t: &T, want: Option<&[u8]>) {
    let f = t.h.feature::<ProfileFeature>().unwrap();
    let mut rx = f.subscribe_notes();
    timeout(S(3600), async {
        loop {
            let p = f.get();
            if p.synced && !p.syncing && device_file(t, "stats.cbor").as_deref() == want {
                return;
            }
            let _ = timeout(S(1), rx.recv()).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "timed out waiting for stats.cbor {want:?} on the card (profile: {:?})",
            f.get()
        )
    });
}

// ---------------------------------------------------------------------------------------------
// stats.layout.get / .set

#[tokio::test(start_paused = true)]
async fn get_and_set_answer_as_the_fixtures_say_and_persist_in_stats_layout() {
    let t =
        start("# my settings\n[link]\nhost_name = \"desk\"\n\n[power.global]\ndim_after_s = 60\n");
    let f = fixture("ipc_stats_layout_get.json");
    assert_eq!(f["params"], Value::Null);
    assert_eq!(get(&t).await, f["result"]);
    assert_eq!(
        m80d::ipc::dispatch(&t.h, "stats.layout.get", None)
            .await
            .unwrap(),
        f["result"],
        "no params"
    );

    let f = fixture("ipc_stats_layout_set.json");
    let before = t.changed();
    assert_eq!(
        call(&t, "stats.layout.set", f["params"].clone())
            .await
            .unwrap(),
        f["result"]
    );
    assert_eq!(get(&t).await, f["result"]);
    assert_eq!(t.feature().layout(), example());
    assert_eq!(t.changed(), before + 1, "changed(\"stats\") once");
    // the config: [stats_layout] as the contract shows it, everything else kept
    let text = t.config_text();
    assert!(
        text.starts_with("# my settings\n[link]\nhost_name = \"desk\"\n"),
        "{text}"
    );
    let cfg = Config::load(&t.config_path()).unwrap();
    assert_eq!(cfg.link.host_name, "desk");
    assert_eq!(
        cfg.features["power"]["global"]["dim_after_s"].as_integer(),
        Some(60)
    );
    let s = &cfg.features["stats_layout"];
    assert_eq!(
        s["shown"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>(),
        ["mem", "cpu", "net", "gpu_temp"]
    );
    assert_eq!(s["interval_ms"].as_integer(), Some(2000));

    // an identical set changes nothing and calls nothing
    let text = t.config_text();
    assert_eq!(
        call(&t, "stats.layout.set", f["params"].clone())
            .await
            .unwrap(),
        f["result"]
    );
    assert_eq!(t.changed(), before + 1);
    assert_eq!(t.config_text(), text);
    // one member at a time keeps the other
    let r = call(&t, "stats.layout.set", json!({"interval_ms": 5000}))
        .await
        .unwrap();
    assert_eq!(
        r,
        json!({"shown": ["mem", "cpu", "net", "gpu_temp"], "interval_ms": 5000})
    );
    let r = call(&t, "stats.layout.set", json!({"shown": ["gpu_mem"]}))
        .await
        .unwrap();
    assert_eq!(r, json!({"shown": ["gpu_mem"], "interval_ms": 5000}));
    assert_eq!(t.changed(), before + 3);
    // the default again: the section leaves the config
    let r = call(
        &t,
        "stats.layout.set",
        fixture("ipc_stats_layout_get.json")["result"].clone(),
    )
    .await
    .unwrap();
    assert_eq!(r, fixture("ipc_stats_layout_get.json")["result"]);
    assert!(
        !t.config_text().contains("stats_layout"),
        "{}",
        t.config_text()
    );
    assert!(t.config_text().contains("dim_after_s = 60"));
    assert_eq!(t.changed(), before + 4);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn bad_values_are_refused_with_their_key_and_change_nothing() {
    let t = start("[link]\nhost_name = \"desk\"\n");
    let text = t.config_text();
    for name in [
        "ipc_stats_layout_set_error.json",
        "ipc_stats_layout_set_interval_error.json",
    ] {
        let f = fixture(name);
        let e = call(&t, "stats.layout.set", f["params"].clone())
            .await
            .unwrap_err();
        assert_eq!(e.code, f["error"]["code"].as_i64().unwrap(), "{name}");
        assert_eq!(e.data, Some(f["error"]["data"].clone()), "{name}");
        assert_eq!(e.message, f["error"]["message"].as_str().unwrap(), "{name}");
    }
    for (p, key) in [
        (json!({}), "shown"),
        (json!({"shown": []}), "shown"),
        (json!({"shown": ["cpu", "cpu"]}), "shown"),
        (json!({"shown": ["fan"]}), "shown"),
        (json!({"shown": "cpu"}), "shown"),
        (json!({"interval_ms": 0}), "interval_ms"),
        (json!({"interval_ms": "1000"}), "interval_ms"),
        // all or nothing: a good shown with a bad interval changes neither
        (
            json!({"shown": ["mem"], "interval_ms": 1500}),
            "interval_ms",
        ),
    ] {
        let e = call(&t, "stats.layout.set", p.clone()).await.unwrap_err();
        assert_eq!(e.code, code::INVALID_PARAMS, "{p}");
        assert_eq!(e.data.unwrap()["key"], key, "{p}");
    }
    let e = m80d::ipc::dispatch(&t.h, "stats.layout.set", None)
        .await
        .unwrap_err();
    assert_eq!(
        (e.code, e.data.unwrap()["key"].clone()),
        (code::INVALID_PARAMS, json!("shown"))
    );
    assert_eq!(
        get(&t).await,
        fixture("ipc_stats_layout_get.json")["result"]
    );
    assert_eq!(t.changed(), 0);
    assert_eq!(t.config_text(), text);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_config_that_cannot_be_written_is_32004_and_changes_nothing() {
    let t = start("[link]\nhost_name = \"desk\"\n");
    // a file the config writer cannot rewrite (not TOML any more)
    std::fs::write(t.config_path(), "[link\n").unwrap();
    let e = call(&t, "stats.layout.set", json!({"interval_ms": 2000}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::IO_ERROR, "{e:?}");
    assert!(e.message.contains("could not be written"), "{}", e.message);
    assert_eq!(
        get(&t).await,
        fixture("ipc_stats_layout_get.json")["result"]
    );
    assert_eq!(t.changed(), 0);
    assert_eq!(t.config_text(), "[link\n");
    // a directory that cannot be written
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(t.config_path(), "[link]\nhost_name = \"desk\"\n").unwrap();
        let dir = t.cfg_dir.path().to_path_buf();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let r = call(&t, "stats.layout.set", json!({"interval_ms": 2000})).await;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(r.unwrap_err().code, code::IO_ERROR);
        assert_eq!(t.feature().layout(), StatsLayout::default());
        assert_eq!(t.changed(), 0);
    }
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_layout_survives_a_restart() {
    let t = start("[link]\nhost_name = \"desk\"\n");
    call(
        &t,
        "stats.layout.set",
        fixture("ipc_stats_layout_set.json")["params"].clone(),
    )
    .await
    .unwrap();
    let T { t: h, cfg_dir } = t;
    h.shutdown().await;
    let t = start_in(cfg_dir, None, |_| {});
    assert_eq!(
        get(&t).await,
        fixture("ipc_stats_layout_set.json")["result"]
    );
    assert_eq!(t.changed(), 0, "a start is not a change");
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the section provider and the profile part

#[tokio::test(start_paused = true)]
async fn the_provider_is_registered_and_builds_the_example_byte_for_byte() {
    let t = start("[link]\nhost_name = \"desk\"\n");
    let reg = sections(&t.h).unwrap();
    assert!(reg.names().contains(&"stats"), "{:?}", reg.names());
    let p = t.feature().section_provider();
    assert_eq!((p.name(), p.max_bytes()), ("stats", 256));
    assert_eq!(
        p.build().unwrap(),
        None,
        "the default layout: no stats.cbor"
    );
    call(
        &t,
        "stats.layout.set",
        fixture("ipc_stats_layout_set.json")["params"].clone(),
    )
    .await
    .unwrap();
    let c = p.build().unwrap().unwrap();
    assert_eq!(c.bytes, cbor_of("stats_section_example.json"));
    assert!(c.assets.is_empty());
    // profile.get lists the section with the file's size
    let prof = t.h.feature::<ProfileFeature>().unwrap();
    let mut rx = prof.subscribe_notes();
    let s = timeout(S(60), async {
        loop {
            if let Some(s) = prof.get().sections.into_iter().find(|s| s.name == "stats") {
                if s.bytes.is_some() {
                    return s;
                }
            }
            let _ = timeout(S(1), rx.recv()).await;
        }
    })
    .await
    .expect("stats in profile.get");
    assert_eq!(
        s.bytes,
        Some(cbor_of("stats_section_example.json").len() as u64)
    );
    t.shutdown().await;
}

/// The service writes `stats.cbor` only for layouts `stats.layout.set` accepts; for each such case of
/// `stats_section_cases.json` its bytes are the case's and the device reads the same layout back.
#[test]
fn the_service_builds_the_cases_the_device_reads_as_written() {
    use m80d::features::stats::layout::{section_bytes, section_for};
    let default = StatsLayout::default();
    assert_eq!(
        section_bytes(&default),
        cbor_of("stats_section_default.json")
    );
    assert_eq!(
        section_for(&default),
        None,
        "no file for the default layout"
    );
    assert_eq!(
        serde_json::to_value(&default).unwrap(),
        json!({
            "shown": fixture("stats_section_default.json")["decoded"]["shown"],
            "interval_ms": fixture("stats_section_default.json")["decoded"]["interval_ms"],
        })
    );
    assert_eq!(
        section_for(&example()),
        Some(cbor_of("stats_section_example.json"))
    );
    let mut written = 0;
    for c in fixture("stats_section_cases.json").as_array().unwrap() {
        let d = &c["decoded"];
        let Some(o) = d.as_object() else { continue };
        let keys: Vec<&str> = o.keys().map(String::as_str).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        if sorted != ["interval_ms", "shown", "v"] || d["v"] != 1 {
            continue;
        }
        let params = json!({"shown": d["shown"], "interval_ms": d["interval_ms"]});
        let Ok(l) = m80d::features::stats::layout::apply_params(&default, Some(&params)) else {
            continue;
        };
        assert_eq!(
            m80_proto::to_hex(&section_bytes(&l)),
            c["cbor_hex"].as_str().unwrap(),
            "{}",
            c["name"]
        );
        assert_eq!(
            serde_json::to_value(&l).unwrap(),
            c["layout"],
            "{}",
            c["name"]
        );
        assert_eq!(c["source"], "section");
        written += 1;
    }
    assert_eq!(written, 2, "default and example");
}

#[tokio::test(start_paused = true)]
async fn export_and_import_round_trip_and_an_archive_without_the_part_resets() {
    let t = start("[link]\nhost_name = \"desk\"\n");
    let dir = tempfile::tempdir().unwrap();
    let export = |name: &str| dir.path().join(name).display().to_string();
    // the default layout exports no part
    call(
        &t,
        "profile.export",
        json!({"path": export("default.m80profile")}),
    )
    .await
    .unwrap();
    let a = read_archive(&export("default.m80profile"));
    assert!(a["parts"].get("stats").is_none(), "{a}");
    // a chosen layout exports archive_part_stats.json
    call(
        &t,
        "stats.layout.set",
        fixture("ipc_stats_layout_set.json")["params"].clone(),
    )
    .await
    .unwrap();
    call(
        &t,
        "profile.export",
        json!({"path": export("work.m80profile")}),
    )
    .await
    .unwrap();
    let a = read_archive(&export("work.m80profile"));
    assert_eq!(a["parts"]["stats"], fixture("archive_part_stats.json"));
    // back to the default, then the archive brings the layout back
    call(
        &t,
        "stats.layout.set",
        json!({"shown": ["cpu", "gpu", "mem", "net"], "interval_ms": 1000}),
    )
    .await
    .unwrap();
    let before = t.changed();
    let r = call(
        &t,
        "profile.import",
        json!({"path": export("work.m80profile"), "replace": true}),
    )
    .await
    .unwrap();
    assert!(
        r["parts"].as_array().unwrap().contains(&json!("stats")),
        "{r}"
    );
    assert_eq!(t.feature().layout(), example());
    assert_eq!(t.changed(), before + 1);
    assert!(t.config_text().contains("[stats_layout]"));
    // an archive with a bad part is refused and changes nothing
    let mut bad = a.clone();
    bad["parts"]["stats"] = json!({"shown": ["cpu", "fan"], "interval_ms": 2000});
    std::fs::write(export("bad.m80profile"), serde_json::to_vec(&bad).unwrap()).unwrap();
    let e = call(
        &t,
        "profile.import",
        json!({"path": export("bad.m80profile"), "replace": true}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, code::INVALID_PARAMS, "{e:?}");
    assert_eq!(t.feature().layout(), example());
    // an archive without the part resets the layout to the default
    call(
        &t,
        "profile.import",
        json!({"path": export("default.m80profile"), "replace": true}),
    )
    .await
    .unwrap();
    assert_eq!(t.feature().layout(), StatsLayout::default());
    assert!(!t.config_text().contains("stats_layout"));
    assert_eq!(t.changed(), before + 2);
    t.shutdown().await;
}

fn read_archive(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

// ---------------------------------------------------------------------------------------------
// with the real profile feature and m80-sim's channel 7

#[tokio::test(start_paused = true)]
async fn the_layout_reaches_the_card_as_stats_cbor_and_leaves_it_for_the_default() {
    let config = format!("[link]\nhost_id = \"{WORK}\"\nhost_name = \"test-mac\"\n");
    let t = start_in(
        tempfile::tempdir().unwrap(),
        Some(&config),
        simprofile::start,
    );
    t.linked(1).await;
    card_holds(&t, None).await;
    assert!(
        device_file(&t, "theme.cbor").is_some(),
        "the profile reached the card"
    );
    let rev0 = t.h.feature::<ProfileFeature>().unwrap().get().rev;
    call(
        &t,
        "stats.layout.set",
        fixture("ipc_stats_layout_set.json")["params"].clone(),
    )
    .await
    .unwrap();
    card_holds(&t, Some(&cbor_of("stats_section_example.json"))).await;
    let cached = simprofile::cached(t.sim.root(), &HostId::from_hex(WORK).unwrap()).unwrap();
    assert!(cached.manifest.files.0.contains_key("stats.cbor"));
    let rev1 = t.h.feature::<ProfileFeature>().unwrap().get().rev;
    assert_ne!(rev1, rev0);
    call(
        &t,
        "stats.layout.set",
        json!({"shown": ["cpu", "gpu", "mem", "net"], "interval_ms": 1000}),
    )
    .await
    .unwrap();
    card_holds(&t, None).await;
    let cached = simprofile::cached(t.sim.root(), &HostId::from_hex(WORK).unwrap()).unwrap();
    assert!(!cached.manifest.files.0.contains_key("stats.cbor"));
    assert_eq!(
        t.h.feature::<ProfileFeature>().unwrap().get().rev,
        rev0,
        "the default layout is the profile it was before"
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_layout_set_with_no_device_is_delivered_by_the_next_sync() {
    let config = format!("[link]\nhost_id = \"{WORK}\"\nhost_name = \"test-mac\"\n");
    let t = start_in(tempfile::tempdir().unwrap(), Some(&config), |s| {
        simprofile::start(s);
        s.set_online(false);
    });
    call(
        &t,
        "stats.layout.set",
        fixture("ipc_stats_layout_set.json")["params"].clone(),
    )
    .await
    .unwrap();
    assert!(t.h.link().session().is_none());
    t.sim.set_online(true);
    t.linked(1).await;
    card_holds(&t, Some(&cbor_of("stats_section_example.json"))).await;
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the cadence stays the device's

#[tokio::test(start_paused = true)]
async fn the_cadence_is_what_the_device_subscribed() {
    let t = start("[link]\nhost_name = \"desk\"\n");
    t.linked(1).await;
    call(&t, "stats.layout.set", json!({"interval_ms": 5000}))
        .await
        .unwrap();
    assert_eq!(
        t.h.status().stats_stream.interval_ms,
        1000,
        "the layout alone does not change the service's cadence"
    );
    t.sim.subscribe(2000, None).await.unwrap();
    let mut rx = t.h.watch_stream();
    timeout(S(60), rx.wait_for(|s| s.interval_ms == 2000 && s.active))
        .await
        .expect("stats_stream follows SUBSCRIBE")
        .unwrap();
    let st = t.h.status().stats_stream;
    assert_eq!((st.interval_ms, st.keys), (2000, None));
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the problem stats.disabled

#[tokio::test(start_paused = true)]
async fn stats_disabled_is_reported_while_stats_are_off_and_only_then() {
    let t = start("[stats]\nenabled = false\n");
    let want = read_json("docs/contracts/lifecycle/fixtures/problems_examples.json")
        ["stats.disabled"]
        .clone();
    let path = t.config_path().display().to_string();
    let list = problems(&t.h).list();
    let p = list
        .iter()
        .find(|p| p.id == "stats.disabled")
        .expect("stats.disabled");
    assert_eq!(p.severity, Severity::Info);
    assert_eq!(json!(p.severity), want["severity"]);
    assert_eq!(p.title, want["title"].as_str().unwrap());
    assert_eq!(p.feature, want["feature"].as_str().unwrap());
    assert!(p.action.is_none() && want.get("action").is_none());
    let example_path = "/Users/me/Library/Application Support/dev.m80.m80d/config.toml";
    assert_eq!(
        p.detail,
        want["detail"]
            .as_str()
            .unwrap()
            .replace(example_path, &path)
    );
    assert_eq!(
        p.detail,
        format!("[stats] enabled = false in {path}, so the keyboard shows no live stats.")
    );
    assert_eq!(
        t.h.status()
            .problems
            .iter()
            .filter(|p| p.id == "stats.disabled")
            .count(),
        1
    );
    // never cleared in this run: a session and its end leave it
    t.linked(1).await;
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(S(600), rx.wait_for(|s| s.linked().is_none()))
        .await
        .unwrap()
        .unwrap();
    assert!(problems(&t.h)
        .list()
        .iter()
        .any(|p| p.id == "stats.disabled"));
    t.shutdown().await;

    let t = start("[stats]\nenabled = true\n");
    t.linked(1).await;
    assert!(!problems(&t.h).list().iter().any(|p| p.feature == "stats"));
    t.shutdown().await;
}
