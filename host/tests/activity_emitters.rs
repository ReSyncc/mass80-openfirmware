//! activity: the emitters of gaps1-activity-host (`docs/contracts/gaps1/README.md` "Row 4", "Activity
//! kinds") in a running service against m80-sim: the profile feature's `profile_sync` entries and its
//! problem `profile.sync_failed` (`docs/contracts/lifecycle/README.md` "Problem ids", through
//! `problems(&h).list()`), and the settings_device feature's `keyboard_setting` entries, checked against
//! `fixtures/activity_kinds.json` and the lifecycle contract's `problems_examples.json`.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Harness;
use m80_ipc::api::activity::Entry;
use m80_ipc::api::profile::Profile;
use m80_link::Connector;
use m80_proto::chan::profile::{method as pm, HostId, Rev};
use m80_proto::{from_hex, Value as V};
use m80_sim::chan::profile as simprofile;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::convert::json_to_cbor;
use m80d::feature::BoxFuture;
use m80d::features::activity::activity;
use m80d::features::lifecycle::problems;
use m80d::features::profile::{
    sections, ProfileFeature, SectionContent, SectionError, SectionProvider,
};
use m80d::features::settings_device::{device_settings, wire, DeviceSettingHandler, Rejection};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceHandle, ServiceOptions, StaticLister, WithoutFeatures};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::time::timeout;

const S: fn(u64) -> Duration = Duration::from_secs;
const WORK: &str = "000102030405060708090a0b0c0d0e0f";
const REV_OLD: &str = "f7d4aa004980f591";
const REV_NEW: &str = "ba334df4ccf02199";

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

fn kinds_fixture(kind: &str) -> Vec<Value> {
    read_json("docs/contracts/gaps1/fixtures/activity_kinds.json")[kind]
        .as_array()
        .unwrap()
        .clone()
}

/// `docs/contracts/theme/fixtures/section_<id>.json`'s bytes.
fn section(id: &str) -> Vec<u8> {
    from_hex(
        read_json(&format!("docs/contracts/theme/fixtures/section_{id}.json"))["cbor_hex"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

/// The newest entries of `kind`, newest first.
fn entries(h: &ServiceHandle, kind: &str) -> Vec<Entry> {
    activity(h)
        .unwrap()
        .recent(200)
        .into_iter()
        .filter(|e| e.kind == kind)
        .collect()
}

/// Waits (bounded) until there are `n` entries of `kind`.
async fn until_entries(h: &ServiceHandle, kind: &str, n: usize) -> Vec<Entry> {
    timeout(S(600), async {
        loop {
            let v = entries(h, kind);
            if v.len() >= n {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "timed out waiting for {n} {kind} entries: {:?}",
            entries(h, kind)
        )
    })
}

// ---------------------------------------------------------------------------------------------
// profile_sync and profile.sync_failed

/// A section provider whose bytes the test sets.
#[derive(Debug)]
struct Fake {
    name: &'static str,
    bytes: Mutex<Option<Vec<u8>>>,
}

impl Fake {
    fn new(name: &'static str, bytes: &[u8]) -> Arc<Fake> {
        Arc::new(Fake {
            name,
            bytes: Mutex::new(Some(bytes.to_vec())),
        })
    }
}

impl SectionProvider for Fake {
    fn name(&self) -> &'static str {
        self.name
    }
    fn max_bytes(&self) -> usize {
        8192
    }
    fn build(&self) -> Result<Option<SectionContent>, SectionError> {
        Ok(self
            .bytes
            .lock()
            .unwrap()
            .clone()
            .map(|bytes| SectionContent {
                bytes,
                assets: vec![],
            }))
    }
    fn export(&self) -> Result<Option<Value>, SectionError> {
        Ok(None)
    }
    fn check_import(&self, _part: Option<&Value>) -> Result<(), SectionError> {
        Ok(())
    }
    fn apply_import(&self, _part: Option<&Value>) -> Result<(), SectionError> {
        Ok(())
    }
}

struct P {
    t: Harness,
    _cfg: TempDir,
    _sd: TempDir,
}

/// m80d against a sim with channel 7, the config `host_id` WORK and `[profile] name`, a fake `theme`
/// provider (without the real theme and deck features, whose providers would claim the names, nor the
/// home feature, whose `home.cbor` would change the revs), seeded by `seed` before the service starts.
fn profile_service(name: &str, theme: &Arc<Fake>, seed: impl FnOnce(&Sim)) -> P {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    simprofile::start(&sim);
    seed(&sim);
    let cfg = tempfile::tempdir().unwrap();
    let path = cfg.path().join("config.toml");
    std::fs::write(
        &path,
        format!("[link]\nhost_id = \"{WORK}\"\nhost_name = \"test-mac\"\n\n[profile]\nname = \"{name}\"\n"),
    )
    .unwrap();
    let mut c = Config::load(&path).unwrap();
    let store = tempfile::tempdir().unwrap();
    c.plugins.store_dir = store.path().display().to_string();
    let connector: Arc<dyn Connector> = sim.connector();
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["theme", "deck", "home"]));
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config: c,
            config_path: path,
            connector,
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: ext,
        },
        &private,
    );
    let h = service.handle();
    sections(&h)
        .unwrap()
        .register(theme.clone() as Arc<dyn SectionProvider>)
        .unwrap();
    P {
        t: Harness {
            sim,
            service: Some(service),
            h,
            sd: tempfile::tempdir().unwrap(),
            store,
            private,
        },
        _cfg: cfg,
        _sd: sd,
    }
}

fn profile(t: &Harness) -> &ProfileFeature {
    t.h.feature::<ProfileFeature>().unwrap()
}

async fn until_profile(t: &Harness, what: &str, pred: impl Fn(&Profile) -> bool) -> Profile {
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
    .unwrap_or_else(|_| panic!("timed out waiting for: {what} ({:?})", f.get()))
}

async fn synced(t: &Harness) -> Profile {
    until_profile(t, "synced", |p| p.synced && !p.syncing && p.error.is_none()).await
}

fn sync_failed(h: &ServiceHandle) -> Option<m80_ipc::api::service::Problem> {
    problems(h)
        .list()
        .into_iter()
        .find(|p| p.id == "profile.sync_failed")
}

/// A sync with an upload is one entry naming the uploaded section; a rename alone is `name`; a device
/// already holding the rev gets none.
#[tokio::test(start_paused = true)]
async fn profile_sync_entries_for_uploads_and_none_for_a_matching_rev() {
    let theme = Fake::new("theme", &section("paper"));
    let p = profile_service("Work Mac", &theme, |sim| {
        simprofile::seed(
            sim.root(),
            HostId::from_hex(WORK).unwrap(),
            Rev::from_hex(REV_OLD).unwrap(),
            "Work Mac",
            &[("theme", &section("graphite"))],
        )
        .unwrap();
    });
    let t = &p.t;
    let prof = synced(t).await;
    assert_eq!(prof.rev, REV_NEW);
    let v = until_entries(&t.h, "profile_sync", 1).await;
    let example = &kinds_fixture("profile_sync")[0];
    assert_eq!(v[0].title, example["title"].as_str().unwrap());
    assert_eq!(v[0].detail, "theme");
    assert_eq!(
        v[0].data,
        Some(json!({"rev": REV_NEW, "sections": ["theme"]}))
    );
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(v[0].data.as_ref().unwrap()), keys(&example["data"]));

    // only the name changes: nothing is uploaded, the entry says `name`
    m80d::ipc::dispatch(&t.h, "profile.rename", Some(json!({"name": "Studio"})))
        .await
        .unwrap();
    let renamed = until_profile(t, "renamed and synced", |q| {
        q.name == "Studio" && q.synced && !q.syncing
    })
    .await;
    let v = until_entries(&t.h, "profile_sync", 2).await;
    assert_eq!(v[0].detail, "name");
    assert_eq!(v[0].data, Some(json!({"rev": renamed.rev, "sections": []})));
    assert!(sync_failed(&t.h).is_none());
    p.t.shutdown().await;

    // the device already holds this computer's rev: STATE and LIST, no COMMIT, no entry
    let theme = Fake::new("theme", &section("paper"));
    let p = profile_service("Work Mac", &theme, |sim| {
        simprofile::seed(
            sim.root(),
            HostId::from_hex(WORK).unwrap(),
            Rev::from_hex(REV_NEW).unwrap(),
            "Work Mac",
            &[("theme", &section("paper"))],
        )
        .unwrap();
    });
    synced(&p.t).await;
    tokio::time::sleep(S(5)).await;
    assert!(
        entries(&p.t.h, "profile_sync").is_empty(),
        "a matching rev is no sync"
    );
    p.t.shutdown().await;
}

/// A failure is one entry (and a retry failing the same way adds none) and sets `profile.sync_failed` with
/// the error's message; the next success clears it; a failure after a success is a new entry; the end of the
/// session clears the problem.
#[tokio::test(start_paused = true)]
async fn one_failure_entry_per_error_and_the_problem_follows_the_error() {
    let theme = Fake::new("theme", &section("paper"));
    let p = profile_service("Work Mac", &theme, |sim| sim.update(|s| s.sd.absent = true));
    let t = &p.t;
    let prof = until_profile(t, "error", |q| q.error.is_some() && !q.syncing).await;
    let err = prof.error.unwrap();
    assert_eq!(err.code, "no_sd_card");

    let failed = until_entries(&t.h, "profile_sync", 1).await;
    let example = &kinds_fixture("profile_sync")[1];
    assert_eq!(failed[0].title, example["title"].as_str().unwrap());
    assert_eq!(failed[0].detail, example["detail"].as_str().unwrap());
    assert_eq!(failed[0].data.as_ref(), Some(&example["data"]));

    // the problem: the lifecycle contract's example, since_ms aside
    let got = sync_failed(&t.h).expect("profile.sync_failed is set");
    let mut want = read_json("docs/contracts/lifecycle/fixtures/problems_examples.json")
        ["profile.sync_failed"]
        .clone();
    want["since_ms"] = json!(got.since_ms);
    assert_eq!(serde_json::to_value(&got).unwrap(), want);
    assert_eq!(
        got.detail, err.message,
        "the error's message, as the service has it"
    );

    // a change syncs again and fails the same way: still one entry
    let states = t.sim.with(|s| s.count(7, pm::STATE));
    *theme.bytes.lock().unwrap() = Some(section("graphite"));
    sections(&t.h).unwrap().changed("theme");
    tokio::time::sleep(S(5)).await;
    until_profile(t, "failed again", |q| q.error.is_some() && !q.syncing).await;
    assert!(
        t.sim.with(|s| s.count(7, pm::STATE)) > states,
        "a second attempt was made"
    );
    assert_eq!(entries(&t.h, "profile_sync").len(), 1, "once per error");
    assert!(sync_failed(&t.h).is_some());

    // a card: the next sync succeeds, the problem clears, the sync is recorded
    t.sim.update(|s| s.sd.absent = false);
    sections(&t.h).unwrap().changed("theme");
    synced(t).await;
    assert!(sync_failed(&t.h).is_none(), "cleared by the success");
    let v = until_entries(&t.h, "profile_sync", 2).await;
    assert_eq!(v[0].title, "Profile synced to the keyboard");
    assert_eq!(v[0].detail, "theme");

    // the same failure after a success is a new entry
    t.sim.update(|s| s.sd.absent = true);
    *theme.bytes.lock().unwrap() = Some(section("paper"));
    sections(&t.h).unwrap().changed("theme");
    let v = until_entries(&t.h, "profile_sync", 3).await;
    assert_eq!(
        (v[0].title.as_str(), v[0].detail.as_str()),
        ("Profile sync failed", "the keyboard has no SD card")
    );
    assert!(sync_failed(&t.h).is_some());

    // the session ends: the problem goes with it
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(S(600), rx.wait_for(|s| s.linked().is_none()))
        .await
        .unwrap()
        .unwrap();
    timeout(S(60), async {
        while sync_failed(&t.h).is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("cleared at unlink");
    p.t.shutdown().await;
}

/// Without the activity feature the profile feature syncs and reports its problem as before.
#[tokio::test(start_paused = true)]
async fn the_profile_feature_works_without_the_activity_feature() {
    let theme = Fake::new("theme", &section("paper"));
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    simprofile::start(&sim);
    sim.update(|s| s.sd.absent = true);
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["theme", "deck", "activity"]));
    let store = tempfile::tempdir().unwrap();
    let mut c = common::base_config(store.path());
    c.link.host_id = WORK.into();
    let connector: Arc<dyn Connector> = sim.connector();
    let t = common::start_with_ext(sim, connector, c, sd, store, ext);
    sections(&t.h)
        .unwrap()
        .register(theme as Arc<dyn SectionProvider>)
        .unwrap();
    assert!(activity(&t.h).is_none());
    until_profile(&t, "error", |q| q.error.is_some() && !q.syncing).await;
    assert!(sync_failed(&t.h).is_some());
    t.sim.update(|s| s.sd.absent = false);
    sections(&t.h).unwrap().changed("theme");
    synced(&t).await;
    assert!(sync_failed(&t.h).is_none());
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// keyboard_setting

/// A handler that accepts every value but the theme `sunset` ("unknown theme").
struct Accept(&'static str);

impl DeviceSettingHandler for Accept {
    fn key(&self) -> &'static str {
        self.0
    }
    fn apply<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        value: V,
    ) -> BoxFuture<'a, Result<(), Rejection>> {
        Box::pin(async move {
            match value.as_text() {
                Some("sunset") => Err(Rejection("unknown theme".into())),
                _ => Ok(()),
            }
        })
    }
}

fn changed(key: &str, value: &Value) -> Vec<u8> {
    V::Map(vec![
        (V::text("key"), V::text(key)),
        (V::text("value"), json_to_cbor(value).unwrap()),
    ])
    .to_canonical()
}

/// Every `keyboard_setting` example of `activity_kinds.json` from the report it describes, an unowned key
/// (`Not applied`), and nothing for a report that is not a person's change (a bad payload).
#[tokio::test]
async fn keyboard_setting_entries_for_ok_rejected_and_unknown_key_reports() {
    // fakes for the keys the contract's examples use, in place of the real owners
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["theme", "power"]));
    let t = common::start_ext(|_| {}, |_| {}, ext);
    t.linked(1).await;
    let reg = device_settings(&t.h).unwrap();
    for key in ["theme", "power.override", "brightness"] {
        reg.register(Arc::new(Accept(key))).unwrap();
    }
    let examples = kinds_fixture("keyboard_setting");
    for x in &examples {
        let d = &x["data"];
        let r = t
            .sim
            .request_raw(
                0,
                wire::CHANGED,
                changed(d["key"].as_str().unwrap(), &d["value"]),
            )
            .await;
        assert!(r.is_ok(), "{x}: {r:?}");
    }
    // a key nobody owns: answered ERR 4, recorded as not applied
    let r = t
        .sim
        .request_raw(0, wire::CHANGED, changed("test.unowned", &json!(3)))
        .await;
    assert!(r.is_err());
    // not a report at all: answered ERR 2, not recorded
    let r = t
        .sim
        .request_raw(0, wire::CHANGED, V::text("nonsense").to_canonical())
        .await;
    assert!(r.is_err());

    let v = until_entries(&t.h, "keyboard_setting", examples.len() + 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let v2 = entries(&t.h, "keyboard_setting");
    assert_eq!(
        v2.len(),
        examples.len() + 1,
        "nothing for the bad payload: {v2:?}"
    );
    assert_eq!(v[0].title, "test.unowned changed on the keyboard");
    assert_eq!(v[0].detail, "Not applied");
    assert_eq!(
        v[0].data,
        Some(json!({"key": "test.unowned", "value": 3, "outcome": "unknown_key", "reason": null}))
    );
    let mut oldest_first: Vec<&Entry> = v[1..].iter().collect();
    oldest_first.reverse();
    for (e, x) in oldest_first.iter().zip(&examples) {
        assert_eq!(e.kind, "keyboard_setting");
        assert_eq!(e.title, x["title"].as_str().unwrap(), "{x}");
        assert_eq!(e.detail, x["detail"].as_str().unwrap(), "{x}");
        assert_eq!(e.data.as_ref(), Some(&x["data"]), "{x}");
    }
    t.shutdown().await;
}
