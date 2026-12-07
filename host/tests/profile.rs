//! profile: the m80d feature against m80-sim's channel 7 with fake section providers (paused Tokio
//! time). Covers the service-lane acceptance tests of `docs/contracts/profiles/README.md` and the
//! IPC rules of `docs/contracts/profiles/ipc.md`, loading the contract's fixtures. The simulator's
//! own conformance is `profile_sim.rs`.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Harness;
use m80_ipc::api::profile::{Active, Profile};
use m80_ipc::rpc::ErrorObject;
use m80_link::Connector;
use m80_proto::chan::files::WriteBegin;
use m80_proto::chan::profile::{method as pm, ActiveEvt, Files, HostId, Rev, Source};
use m80_proto::from_hex;
use m80_sim::chan::profile::{self as simprofile, ProfileState};
use m80_sim::{Faults, Sim, SimConfig};
use m80d::config::Config;
use m80d::features::profile::snapshot::{rev_of, Snapshot};
use m80d::features::profile::{
    sections, ProfileFeature, SectionAsset, SectionContent, SectionError, SectionProvider,
};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, Feature, ServiceOptions, StaticLister, WithoutFeatures};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::time::{sleep, timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;
const MS: fn(u64) -> Duration = Duration::from_millis;

const WORK: &str = "000102030405060708090a0b0c0d0e0f";
const STUDIO: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";
const REV_OLD: &str = "f7d4aa004980f591";
const REV_NEW: &str = "ba334df4ccf02199";
const REV_STUDIO: &str = "afeb709bae33cfc5";
const FILES_WRITE_BEGIN: u16 = 3;

// ------------------------------------------------------------------------------------------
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
    read_json(&format!("docs/contracts/profiles/fixtures/{name}"))
}

/// The bytes of `docs/contracts/theme/fixtures/section_<id>.json`.
fn section(id: &str) -> Vec<u8> {
    from_hex(
        read_json(&format!("docs/contracts/theme/fixtures/section_{id}.json"))["cbor_hex"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

fn host(h: &str) -> HostId {
    HostId::from_hex(h).unwrap()
}

fn rev(r: &str) -> Rev {
    Rev::from_hex(r).unwrap()
}

/// `v` with the environment-dependent values the fixtures README names replaced by `null`
/// (checked to be numbers first): `last_sync_ms`, `device_profiles[].last_used`.
fn loose(mut v: Value) -> Value {
    if let Some(t) = v.get_mut("last_sync_ms") {
        assert!(t.is_u64() || t.is_null(), "last_sync_ms {t}");
        *t = Value::Null;
    }
    if let Some(Value::Array(list)) = v.get_mut("device_profiles") {
        for d in list {
            assert!(d["last_used"].is_u64(), "last_used {}", d["last_used"]);
            d["last_used"] = Value::Null;
        }
    }
    v
}

/// A `profile.get` result or notification of the contract's fixtures (written for a service whose
/// only providers are the fakes) with the section the stats feature registers in every service
/// (a core feature, `docs/contracts/gaps1/` "Rows 10 and 11"): no `stats.cbor` while the layout is
/// the default, so the rev and the files stay the fixtures'; listed by `profile.get` as a provider
/// without a file.
fn with_stats(mut v: Value) -> Value {
    let list = v["sections"].as_array_mut().expect("sections");
    list.push(json!({"name": "stats", "bytes": null, "sha256": null, "error": null}));
    list.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    v
}

fn active_of(f: &Value) -> ActiveEvt {
    let p = &f["payload"];
    ActiveEvt {
        host_id: p["host_id"].as_str().map(host),
        rev: p["rev"].as_str().map(rev),
        source: Source::parse(p["source"].as_str().unwrap()).unwrap(),
    }
}

// ------------------------------------------------------------------------------------------
// fake providers

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fail {
    Err,
    Panic,
    TooBig,
}

#[derive(Debug, Default)]
struct FakeState {
    bytes: Option<Vec<u8>>,
    assets: Vec<SectionAsset>,
    fail: Option<Fail>,
    builds: Vec<Instant>,
    part: Option<Value>,
    refuse: Option<String>,
    store_fail: Option<String>,
    imported: Vec<Option<Value>>,
}

#[derive(Debug)]
struct Fake {
    name: &'static str,
    max: usize,
    st: Mutex<FakeState>,
}

impl Fake {
    fn new(name: &'static str, bytes: Option<&[u8]>) -> Arc<Fake> {
        Arc::new(Fake {
            name,
            max: 8192,
            st: Mutex::new(FakeState {
                bytes: bytes.map(<[u8]>::to_vec),
                ..FakeState::default()
            }),
        })
    }

    fn set(&self, f: impl FnOnce(&mut FakeState)) {
        f(&mut self.st.lock().unwrap())
    }

    fn get<R>(&self, f: impl FnOnce(&FakeState) -> R) -> R {
        f(&self.st.lock().unwrap())
    }

    fn builds(&self) -> usize {
        self.get(|s| s.builds.len())
    }
}

impl SectionProvider for Fake {
    fn name(&self) -> &'static str {
        self.name
    }
    fn max_bytes(&self) -> usize {
        self.max
    }
    fn build(&self) -> Result<Option<SectionContent>, SectionError> {
        let (fail, bytes, assets) = {
            let mut s = self.st.lock().unwrap();
            s.builds.push(Instant::now());
            (s.fail, s.bytes.clone(), s.assets.clone())
        };
        match fail {
            Some(Fail::Err) => Err(SectionError("broken on purpose".into())),
            Some(Fail::Panic) => panic!("provider bug on purpose"),
            Some(Fail::TooBig) => Ok(Some(SectionContent {
                bytes: vec![0; self.max + 1],
                assets: vec![],
            })),
            None => Ok(bytes.map(|bytes| SectionContent { bytes, assets })),
        }
    }
    fn export(&self) -> Result<Option<Value>, SectionError> {
        Ok(self.get(|s| s.part.clone()))
    }
    fn check_import(&self, _part: Option<&Value>) -> Result<(), SectionError> {
        match self.get(|s| s.refuse.clone()) {
            Some(m) => Err(SectionError(m)),
            None => Ok(()),
        }
    }
    fn apply_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        if let Some(m) = self.get(|s| s.store_fail.clone()) {
            return Err(SectionError(m));
        }
        self.set(|s| {
            s.imported.push(part.cloned());
            s.part = part.cloned();
        });
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------
// harness

struct T {
    t: Harness,
    _cfg_dir: Option<TempDir>,
    config: PathBuf,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

fn config_text(host_id: &str, name: Option<&str>) -> String {
    let mut s = format!("[link]\nhost_id = \"{host_id}\"\nhost_name = \"test-mac\"\n");
    if let Some(n) = name {
        s.push_str(&format!("\n[profile]\nname = \"{n}\"\n"));
    }
    s
}

fn new_sim(sim_cfg: impl FnOnce(&mut SimConfig)) -> (Sim, TempDir) {
    let sd = tempfile::tempdir().unwrap();
    let mut sc = SimConfig::new(sd.path());
    sim_cfg(&mut sc);
    let sim = Sim::new(sc).unwrap();
    simprofile::start(&sim);
    (sim, sd)
}

/// m80d against `sim` with the config file at `config`; the providers register before the
/// service's tasks run (as a feature's `start` does). The service runs without the real theme
/// and deck features (`WithoutFeatures`): the fake `theme` provider of the contract's fixtures and
/// the fake `deck` provider take their place (the seam refuses a second `theme` or `deck`). The
/// real theme provider driven by this feature is tested in `tests/seams.rs`, the real deck
/// provider in `tests/deck.rs`. Nor the real home feature, whose `home.cbor` (always written) would
/// change the fixtures' revs; its provider is tested in `tests/home.rs`.
fn service(sim: &Sim, config: &Path, providers: &[Arc<Fake>]) -> Harness {
    let mut c = Config::load(config).unwrap_or_default();
    let store = tempfile::tempdir().unwrap();
    c.plugins.store_dir = store.path().display().to_string();
    let connector: Arc<dyn Connector> = sim.connector();
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config: c,
            config_path: config.to_path_buf(),
            connector,
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: without_theme(),
        },
        &private,
    );
    let h = service.handle();
    let reg = sections(&h).expect("profile feature");
    for p in providers {
        reg.register(p.clone() as Arc<dyn SectionProvider>).unwrap();
    }
    Harness {
        sim: sim.clone(),
        service: Some(service),
        h,
        sd: tempfile::tempdir().unwrap(),
        store,
        private,
    }
}

fn without_theme() -> Extensions {
    let mut e = Extensions::default();
    e.insert(WithoutFeatures(vec!["theme", "deck", "home"]));
    e
}

/// A config directory with `text` as config.toml.
fn cfg_dir(text: &str) -> TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("config.toml"), text).unwrap();
    d
}

/// Sim + service, config `config_text(WORK, name)`.
fn start(
    name: Option<&str>,
    providers: &[Arc<Fake>],
    sim_cfg: impl FnOnce(&mut SimConfig),
    seed: impl FnOnce(&Sim),
) -> T {
    let (sim, sd) = new_sim(sim_cfg);
    seed(&sim);
    let d = cfg_dir(&config_text(WORK, name));
    let config = d.path().join("config.toml");
    let mut t = service(&sim, &config, providers);
    t.sd = sd;
    T {
        t,
        _cfg_dir: Some(d),
        config,
    }
}

fn feature(t: &Harness) -> &ProfileFeature {
    t.h.feature::<ProfileFeature>().unwrap()
}

async fn call(t: &Harness, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &Harness) -> Value {
    call(t, "profile.get", json!({})).await.unwrap()
}

/// Waits (bounded) until the profile satisfies `pred`.
async fn until(t: &Harness, what: &str, pred: impl Fn(&Profile) -> bool) -> Profile {
    let f = feature(t);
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

/// Waits until the link is down (as the controller saw it: `active_on_device` null).
async fn unlinked(t: &Harness) {
    let mut rx = t.h.watch_link();
    timeout(S(600), rx.wait_for(|s| s.linked().is_none()))
        .await
        .expect("link down")
        .unwrap();
    until(t, "unlinked", |p| p.active_on_device.is_none()).await;
}

async fn synced(t: &Harness) -> Profile {
    until(t, "synced", |p| p.synced && !p.syncing && p.error.is_none()).await
}

fn count(t: &Harness, chan: u8, method: u16) -> u64 {
    t.sim.with(|s| s.count(chan, method))
}

fn ch7(t: &Harness) -> u64 {
    t.sim.with(|s| {
        s.requests
            .iter()
            .filter(|((c, _), _)| *c == 7)
            .map(|(_, n)| n)
            .sum()
    })
}

fn device_file(t: &Harness, h: &str, file: &str) -> Option<Vec<u8>> {
    std::fs::read(t.sim.root().join(format!("hosts/{h}/{file}"))).ok()
}

fn device_rev(t: &Harness, h: &str) -> Option<Rev> {
    simprofile::cached(t.sim.root(), &host(h)).map(|c| c.manifest.rev)
}

fn changed(t: &Harness, name: &str) {
    sections(&t.h).unwrap().changed(name);
}

// ------------------------------------------------------------------------------------------
// rev

#[test]
fn rev_of_the_example_equals_its_rev() {
    let ex = fixture("rev_example.json");
    let files = Files(
        ex["files"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    from_hex(v.as_str().unwrap()).unwrap().try_into().unwrap(),
                )
            })
            .collect(),
    );
    let name = ex["name"].as_str().unwrap();
    assert_eq!(rev_of(name, &files).hex(), ex["rev"].as_str().unwrap());
    // the section file the example names hashes to its entry, so a snapshot of it has that rev
    let rel = ex["section_files"]["theme.cbor"].as_str().unwrap();
    let p = repo().join("docs/contracts/profiles/fixtures").join(rel);
    let bytes = from_hex(
        serde_json::from_str::<Value>(&std::fs::read_to_string(p).unwrap()).unwrap()["cbor_hex"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let snap = Snapshot::new(
        name.into(),
        BTreeMap::from([(
            "theme".to_string(),
            SectionContent {
                bytes,
                assets: vec![],
            },
        )]),
    );
    assert_eq!(snap.files(), files);
    assert_eq!(snap.rev.hex(), REV_NEW);
}

#[tokio::test(start_paused = true)]
async fn rename_changes_the_rev_identical_content_does_not() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        Some("Work Mac"),
        std::slice::from_ref(&theme),
        |_| {},
        |_| {},
    );
    let p = synced(&t).await;
    assert_eq!((p.name.as_str(), p.rev.as_str()), ("Work Mac", REV_NEW));
    assert_eq!(device_rev(&t, WORK), Some(rev(REV_NEW)));
    // rename: new rev, synced with the new name
    let r = call(&t, "profile.rename", json!({"name": " Studio "}))
        .await
        .unwrap();
    assert_eq!(r, json!({"name": "Studio"}));
    let p = until(&t, "renamed + synced", |p| {
        p.name == "Studio" && p.synced && !p.syncing
    })
    .await;
    assert_ne!(p.rev, REV_NEW);
    let c = simprofile::cached(t.sim.root(), &host(WORK)).unwrap();
    assert_eq!(
        (c.manifest.name.as_str(), c.manifest.rev.hex()),
        ("Studio", p.rev.clone())
    );
    let cfg = Config::load(&t.config).unwrap();
    assert_eq!(cfg.features["profile"]["name"].as_str(), Some("Studio"));
    // back: the same rev as before
    call(&t, "profile.rename", json!({"name": "Work Mac"}))
        .await
        .unwrap();
    let p = until(&t, "renamed back", |p| {
        p.name == "Work Mac" && p.synced && !p.syncing
    })
    .await;
    assert_eq!(p.rev, REV_NEW);
    // identical content: built again, same rev, nothing sent
    let (builds, begins) = (theme.builds(), count(&t, 7, pm::BEGIN));
    changed(&t, "theme");
    sleep(S(2)).await;
    assert_eq!(theme.builds(), builds + 1);
    assert_eq!(count(&t, 7, pm::BEGIN), begins);
    assert_eq!(feature(&t).get().rev, REV_NEW);
    t.t.shutdown().await;
}

// ------------------------------------------------------------------------------------------
// sync

#[tokio::test(start_paused = true)]
async fn the_fixture_story_syncs_and_reports_as_the_fixtures_say() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        Some("Work Mac"),
        &[theme],
        |_| {},
        |sim| {
            let root = sim.root();
            simprofile::seed(
                root,
                host(WORK),
                rev(REV_OLD),
                "Work Mac",
                &[("theme", &section("graphite"))],
            )
            .unwrap();
            simprofile::seed(
                root,
                host(STUDIO),
                rev(REV_STUDIO),
                "Studio Mac",
                &[("theme", &section("paper"))],
            )
            .unwrap();
            simprofile::set_last_used(sim, host(STUDIO), 1_794_413_600);
            // BEGIN takes a while, so the handshake's ACTIVE arrives during the sync
            sim.set_faults(Faults {
                slow_requests: vec![(7, pm::BEGIN, S(1))],
                ..Faults::default()
            });
        },
    );
    let mut notes = feature(&t).subscribe_notes();
    synced(&t).await;
    // the wire: one upload, the fixture's COMMIT manifest, the fixtures' ACTIVE EVTs
    assert_eq!(count(&t, 2, FILES_WRITE_BEGIN), 1);
    assert_eq!(count(&t, 7, pm::BEGIN), 1);
    let c = simprofile::cached(t.sim.root(), &host(WORK)).unwrap();
    let commit = fixture("commit_req.json");
    let manifest: BTreeMap<String, String> = c
        .manifest
        .files
        .0
        .iter()
        .map(|(k, v)| (k.clone(), m80_proto::to_hex(v)))
        .collect();
    assert_eq!(json!(manifest), commit["payload"]["manifest"]);
    assert_eq!(
        c.manifest.rev.hex(),
        commit["payload"]["rev"].as_str().unwrap()
    );
    let begin = fixture("begin_req.json");
    assert_eq!(c.manifest.name, begin["payload"]["name"].as_str().unwrap());
    t.sim_until("ACTIVE sync", |s| {
        s.ext_ref::<ProfileState>()
            .is_some_and(|p| p.sent.len() >= 2)
    })
    .await;
    assert_eq!(
        simprofile::sent(&t.sim),
        [
            active_of(&fixture("active_evt_cache.json")),
            active_of(&fixture("active_evt_sync.json"))
        ]
    );
    // profile.get while linked, after the sync
    let p = until(&t, "ACTIVE sync seen", |p| {
        p.active_on_device
            .as_ref()
            .is_some_and(|a| a.source == "sync")
    })
    .await;
    assert!(p.last_sync_ms.is_some());
    let want = fixture("ipc_profile_get.json");
    assert_eq!(
        loose(get(&t).await),
        loose(with_stats(want["result"].clone()))
    );
    // a notification during the sync: device still on the old rev, syncing
    let want = loose(with_stats(fixture("ipc_profile_notification.json")));
    let mut seen = false;
    while let Ok(n) = notes.try_recv() {
        if loose(serde_json::to_value(&n).unwrap()) == want {
            seen = true;
        }
    }
    assert!(seen, "no notification like ipc_profile_notification.json");
    // not linked: the last list is kept, active_on_device null
    t.sim.set_online(false);
    unlinked(&t).await;
    let want = fixture("ipc_profile_get_unlinked.json");
    assert_eq!(
        loose(get(&t).await),
        loose(with_stats(want["result"].clone()))
    );
    assert_eq!(p.rev, REV_NEW);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn matching_rev_sends_state_and_list_only() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        Some("Work Mac"),
        &[theme],
        |_| {},
        |sim| {
            simprofile::seed(
                sim.root(),
                host(WORK),
                rev(REV_NEW),
                "Work Mac",
                &[("theme", &section("paper"))],
            )
            .unwrap();
        },
    );
    let p = synced(&t).await;
    assert!(p.last_sync_ms.is_some());
    sleep(S(5)).await;
    assert_eq!(count(&t, 7, pm::STATE), 1);
    assert_eq!(count(&t, 7, pm::LIST), 1);
    assert_eq!(ch7(&t), 2, "STATE and LIST only");
    assert_eq!(count(&t, 2, FILES_WRITE_BEGIN), 0, "no file transfer");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn one_changed_section_is_one_upload_and_the_rest_is_kept_by_the_manifest() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let deck = Fake::new("deck", Some(b"deck-1"));
    let t = start(
        None,
        &[theme, deck.clone()],
        |_| {},
        |sim| {
            simprofile::seed(
                sim.root(),
                host(WORK),
                rev(REV_OLD),
                "test-mac",
                &[("theme", &section("graphite")), ("deck", b"deck-1")],
            )
            .unwrap();
        },
    );
    let p = synced(&t).await;
    assert_eq!(p.name, "test-mac", "the HELLO host name");
    assert_eq!(
        count(&t, 2, FILES_WRITE_BEGIN),
        1,
        "only theme.cbor differs"
    );
    assert_eq!(device_file(&t, WORK, "theme.cbor"), Some(section("paper")));
    assert_eq!(device_file(&t, WORK, "deck.cbor"), Some(b"deck-1".to_vec()));
    assert_eq!(device_rev(&t, WORK).map(|r| r.hex()), Some(p.rev.clone()));
    // a change of one section after the handshake: BEGIN straight away, one upload
    deck.set(|s| s.bytes = Some(b"deck-2".to_vec()));
    changed(&t, "deck");
    let p2 = until(&t, "deck synced", |q| {
        q.rev != p.rev && q.synced && !q.syncing
    })
    .await;
    assert_eq!(count(&t, 2, FILES_WRITE_BEGIN), 2);
    assert_eq!(count(&t, 7, pm::STATE), 1, "no STATE for a change");
    assert_eq!(count(&t, 7, pm::COMMIT), 2);
    let c = simprofile::cached(t.sim.root(), &host(WORK)).unwrap();
    assert_eq!(c.manifest.rev.hex(), p2.rev);
    assert_eq!(c.manifest.files.0.len(), 2);
    assert_eq!(c.manifest.files.0["theme.cbor"], sha(&section("paper")));
    assert_eq!(c.manifest.files.0["deck.cbor"], sha(b"deck-2"));
    let names: Vec<&str> = p2.sections.iter().map(|s| s.name.as_str()).collect();
    // `stats`: the stats feature's provider, without a file at the default layout (`with_stats`)
    assert_eq!(names, ["deck", "stats", "theme"]);
    assert_eq!(p2.sections[0].bytes, Some(6));
    assert_eq!(p2.sections[1].bytes, None);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn assets_are_uploaded_before_the_commit_when_the_device_lacks_them() {
    let local = tempfile::tempdir().unwrap();
    let mk = |name: &str, data: &[u8]| {
        let p = local.path().join(name);
        std::fs::write(&p, data).unwrap();
        SectionAsset {
            remote: format!("/cache/wallpapers/{}", m80_proto::to_hex(&sha(data))),
            sha256: sha(data),
            size: data.len() as u64,
            local: p,
        }
    };
    let present = mk("present.bin", &common::bytes(3000, 1));
    let missing = mk("missing.bin", &common::bytes(5000, 2));
    let theme = Fake::new("theme", Some(&section("paper")));
    theme.set(|s| s.assets = vec![present.clone(), missing.clone()]);
    let blocked = missing.remote.clone();
    let t = start(
        None,
        std::slice::from_ref(&theme),
        |_| {},
        |sim| {
            let r = sim.root();
            common::write_file(r, &present.remote[1..], &common::bytes(3000, 1));
            // a directory where the missing asset goes: its upload fails, so no COMMIT
            std::fs::create_dir_all(r.join(&blocked[1..])).unwrap();
        },
    );
    let p = until(&t, "sync failed", |p| p.error.is_some() && !p.syncing).await;
    assert_eq!(p.error.as_ref().unwrap().code, "device");
    assert_eq!(
        count(&t, 7, pm::COMMIT),
        0,
        "the asset upload precedes the COMMIT"
    );
    assert_eq!(device_rev(&t, WORK), None);
    // unblocked: the next change syncs (same rev), uploading only the missing asset
    std::fs::remove_dir(t.sim.root().join(&blocked[1..])).unwrap();
    let before = count(&t, 2, FILES_WRITE_BEGIN);
    changed(&t, "theme");
    synced(&t).await;
    assert_eq!(
        count(&t, 2, FILES_WRITE_BEGIN) - before,
        2,
        "theme.cbor and the missing asset"
    );
    assert_eq!(
        std::fs::read(t.sim.root().join(&missing.remote[1..])).unwrap(),
        common::bytes(5000, 2)
    );
    assert_eq!(count(&t, 7, pm::COMMIT), 1);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_failing_provider_keeps_its_last_good_content_and_recovers() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let deck = Fake::new("deck", Some(b"deck-1"));
    let t = start(None, &[theme.clone(), deck.clone()], |_| {}, |_| {});
    synced(&t).await;
    for (mode, ids, needle) in [
        (Fail::Err, "graphite", "broken on purpose"),
        (Fail::Panic, "slate", "panicked"),
        (Fail::TooBig, "ember", "limit of 8192"),
    ] {
        let before = feature(&t).get().rev;
        deck.set(|s| {
            s.fail = Some(mode);
            s.bytes = Some(b"deck-x".to_vec());
        });
        theme.set(|s| s.bytes = Some(section(ids)));
        changed(&t, "deck");
        changed(&t, "theme");
        let p = until(&t, "theme synced, deck failed", |p| {
            p.rev != before && p.synced && !p.syncing
        })
        .await;
        let d = p.sections.iter().find(|s| s.name == "deck").unwrap();
        assert!(
            d.error.as_deref().is_some_and(|e| e.contains(needle)),
            "{mode:?}: {d:?}"
        );
        assert_eq!(d.bytes, Some(6), "{mode:?}: last good content");
        let th = p.sections.iter().find(|s| s.name == "theme").unwrap();
        assert_eq!(th.error, None);
        assert_eq!(
            device_file(&t, WORK, "deck.cbor"),
            Some(b"deck-1".to_vec()),
            "{mode:?}"
        );
        assert_eq!(
            device_file(&t, WORK, "theme.cbor"),
            Some(section(ids)),
            "{mode:?}"
        );
        assert_eq!(p.error, None, "the sync itself succeeded");
    }
    // the next changed() recovers
    deck.set(|s| {
        s.fail = None;
        s.bytes = Some(b"deck-2".to_vec());
    });
    changed(&t, "deck");
    until(&t, "deck recovered", |p| {
        p.synced && p.sections.iter().all(|s| s.error.is_none())
    })
    .await;
    synced(&t).await;
    assert_eq!(device_file(&t, WORK, "deck.cbor"), Some(b"deck-2".to_vec()));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn last_good_content_survives_a_service_restart() {
    let (sim, _sd) = new_sim(|_| {});
    let d = cfg_dir(&config_text(WORK, Some("Work Mac")));
    let config = d.path().join("config.toml");
    let theme = Fake::new("theme", Some(&section("paper")));
    let deck = Fake::new("deck", Some(b"deck-1"));
    let t = service(&sim, &config, &[theme.clone(), deck]);
    let p = synced(&t).await;
    t.shutdown().await;
    assert!(d
        .path()
        .join(format!("profile/{WORK}/state.json"))
        .is_file());
    // the next run: deck fails from the start, plugins never built successfully
    let deck = Fake::new("deck", Some(b"deck-other"));
    deck.set(|s| s.fail = Some(Fail::Err));
    let plugins = Fake::new("plugins", Some(b"p"));
    plugins.set(|s| s.fail = Some(Fail::Err));
    let begins = sim.with(|s| s.count(7, pm::BEGIN));
    let t = service(&sim, &config, &[theme, deck, plugins]);
    assert!(feature(&t).store_dir().is_some());
    let q = until(&t, "confirmed", |q| {
        q.synced && !q.syncing && q.last_sync_ms.is_some()
    })
    .await;
    assert_eq!(q.rev, p.rev, "the persisted deck stays in the profile");
    let deck_s = q.sections.iter().find(|s| s.name == "deck").unwrap();
    assert_eq!((deck_s.bytes, deck_s.error.is_some()), (Some(6), true));
    let plug = q.sections.iter().find(|s| s.name == "plugins").unwrap();
    assert_eq!(
        (plug.bytes, plug.error.is_some()),
        (None, true),
        "never built: no file"
    );
    assert_eq!(
        sim.with(|s| s.count(7, pm::BEGIN)),
        begins,
        "nothing to transfer"
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn link_drop_during_a_sync_changes_nothing_and_the_next_handshake_syncs() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        Some("Work Mac"),
        &[theme],
        |_| {},
        |sim| {
            simprofile::seed(
                sim.root(),
                host(WORK),
                rev(REV_OLD),
                "Work Mac",
                &[("theme", &section("graphite"))],
            )
            .unwrap();
            sim.set_faults(Faults {
                slow_requests: vec![(2, FILES_WRITE_BEGIN, S(30))],
                ..Faults::default()
            });
        },
    );
    t.sim_until("upload started", |s| s.count(2, FILES_WRITE_BEGIN) >= 1)
        .await;
    t.sim.set_online(false);
    let p = until(&t, "sync failed", |p| p.error.is_some() && !p.syncing).await;
    assert_eq!(p.error.unwrap().code, "link");
    assert!(!p.synced);
    assert_eq!(
        simprofile::active(&t.sim).rev,
        Some(rev(REV_OLD)),
        "nothing active changed"
    );
    assert_eq!(device_rev(&t, WORK), Some(rev(REV_OLD)));
    t.sim.set_faults(Faults::default());
    t.sim.set_online(true);
    let p = synced(&t).await;
    assert_eq!(p.rev, REV_NEW);
    assert_eq!(device_rev(&t, WORK), Some(rev(REV_NEW)));
    assert!(
        !t.sim
            .root()
            .join(format!("hosts/{WORK}/.incoming"))
            .exists(),
        "no staging left"
    );
    t.t.shutdown().await;
}

fn occupy_files_channel(sim: &Sim) {
    sim.update(|s| {
        s.sd.keep_xfers_on_hello = true;
        for i in 0..m80_sim::sd::MAX_XFERS {
            let req = WriteBegin {
                path: format!("/busy{i}"),
                size: 4,
                sha256: [0; 32],
            };
            s.sd.write_begin(&req, 4096).unwrap();
        }
    });
}

#[tokio::test(start_paused = true)]
async fn files_busy_is_retried_every_2_s() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(None, &[theme], |_| {}, occupy_files_channel);
    t.sim_until("retried", |s| s.count(2, FILES_WRITE_BEGIN) >= 4)
        .await;
    let p = feature(&t).get();
    assert!(p.syncing && p.error.is_none(), "{p:?}");
    let t0 = Instant::now();
    t.sim.update(|s| s.sd.abort_all());
    synced(&t).await;
    assert!(t0.elapsed() <= S(3), "the next 2 s retry succeeds");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn files_busy_for_30_s_is_busy_then_retried_every_60_s() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(None, &[theme], |_| {}, occupy_files_channel);
    let started = Instant::now();
    let p = until(&t, "busy", |p| {
        p.error.as_ref().is_some_and(|e| e.code == "busy")
    })
    .await;
    assert!(!p.syncing);
    let waited = started.elapsed();
    assert!((S(29)..=S(40)).contains(&waited), "{waited:?}");
    let attempts = count(&t, 2, FILES_WRITE_BEGIN);
    assert!(
        (14..=17).contains(&attempts),
        "every 2 s for 30 s: {attempts}"
    );
    let failed = Instant::now();
    let states = count(&t, 7, pm::STATE);
    // the idle uploads expire on the device after 60 s, so the retry gets through
    synced(&t).await;
    assert!(failed.elapsed() >= S(59), "{:?}", failed.elapsed());
    assert_eq!(
        count(&t, 7, pm::STATE),
        states + 1,
        "a new attempt starts with STATE"
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn no_sd_card_is_reported() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        None,
        &[theme],
        |_| {},
        |sim| sim.update(|s| s.sd.absent = true),
    );
    let p = until(&t, "error", |p| p.error.is_some()).await;
    assert_eq!(p.error.unwrap().code, "no_sd_card");
    assert_eq!(count(&t, 7, pm::BEGIN), 0);
    assert!(!p.synced);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_device_without_profile_is_unsupported_and_gets_no_channel_7_request() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        None,
        &[theme],
        |c| c.caps.retain(|c| c != "profile"),
        |_| {},
    );
    t.linked(1).await;
    let p = until(&t, "error", |p| p.error.is_some()).await;
    assert_eq!(p.error.unwrap().code, "unsupported");
    let e = call(&t, "profile.forget_on_device", json!({"host_id": STUDIO}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32003);
    sleep(S(30)).await;
    assert_eq!(ch7(&t), 0, "no channel 7 request");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn two_services_take_turns_against_one_device() {
    let (sim, _sd) = new_sim(|_| {});
    let a = cfg_dir(&config_text(WORK, Some("Mac A")));
    let b = cfg_dir(&config_text(STUDIO, Some("Mac B")));
    let theme_a = || Fake::new("theme", Some(&section("paper")));
    let theme_b = || Fake::new("theme", Some(&section("graphite")));
    let turn = |cfg: &TempDir, theme: Arc<Fake>, id: &'static str, source: &'static str| {
        let sim = sim.clone();
        let config = cfg.path().join("config.toml");
        async move {
            let t = service(&sim, &config, &[theme]);
            let p = synced(&t).await;
            let want = Active {
                host_id: Some(id.into()),
                rev: Some(p.rev.clone()),
                source: source.into(),
            };
            until(&t, "own profile active", |q| {
                q.active_on_device.as_ref() == Some(&want)
            })
            .await;
            t.shutdown().await;
            p.rev
        }
    };
    let rev_a = turn(&a, theme_a(), WORK, "sync").await;
    let rev_b = turn(&b, theme_b(), STUDIO, "sync").await;
    assert_ne!(rev_a, rev_b);
    let (uploads, commits) = sim.with(|s| (s.count(2, FILES_WRITE_BEGIN), s.count(7, pm::COMMIT)));
    assert_eq!((uploads, commits), (2, 2));
    // second turns: the cached profile is active at once, nothing is transferred
    assert_eq!(turn(&a, theme_a(), WORK, "cache").await, rev_a);
    assert_eq!(turn(&b, theme_b(), STUDIO, "cache").await, rev_b);
    let after = sim.with(|s| (s.count(2, FILES_WRITE_BEGIN), s.count(7, pm::COMMIT)));
    assert_eq!(after, (uploads, commits));
    assert_eq!(simprofile::all_cached(sim.root()).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn builds_are_debounced_by_200_ms_and_never_concurrent() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(None, std::slice::from_ref(&theme), |_| {}, |_| {});
    synced(&t).await;
    assert_eq!(theme.builds(), 1, "once after register");
    let t0 = Instant::now();
    changed(&t, "theme");
    sleep(MS(50)).await;
    changed(&t, "theme");
    sleep(MS(100)).await;
    changed(&t, "theme");
    sleep_until(t0 + MS(199)).await;
    assert_eq!(theme.builds(), 1, "never sooner than 200 ms");
    sleep_until(t0 + MS(201)).await;
    assert_eq!(theme.builds(), 2, "one build for the burst");
    let at = theme.get(|s| s.builds[1]);
    assert!(at >= t0 + MS(200), "{:?}", at - t0);
    sleep(S(1)).await;
    assert_eq!(theme.builds(), 2);
    assert_eq!(sections(&t.h).unwrap().changed_count("theme"), 3);
    t.t.shutdown().await;
}

async fn sleep_until(t: Instant) {
    tokio::time::sleep_until(t).await;
}

// ------------------------------------------------------------------------------------------
// IPC

#[tokio::test(start_paused = true)]
async fn rename_follows_its_rules() {
    let t = start(None, &[], |_| {}, |_| {});
    let f = fixture("ipc_profile_rename.json");
    assert_eq!(
        call(&t, "profile.rename", f["params"].clone())
            .await
            .unwrap(),
        f["result"]
    );
    for bad in [
        json!({"name": ""}),
        json!({"name": "   "}),
        json!({"name": "x".repeat(49)}),
        json!({"name": "a\u{1}b"}),
        json!({"name": 3}),
        json!({}),
    ] {
        let e = call(&t, "profile.rename", bad.clone()).await.unwrap_err();
        assert_eq!(
            (e.code, e.data.clone()),
            (-32602, Some(json!({"key": "name"}))),
            "{bad}"
        );
    }
    let ok = call(&t, "profile.rename", json!({"name": "é".repeat(24)}))
        .await
        .unwrap();
    assert_eq!(ok["name"].as_str().unwrap().len(), 48);
    until(&t, "renamed", |p| p.name == "é".repeat(24)).await;
    t.t.shutdown().await;
    // config.toml cannot be written: -32004, nothing changed
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("file"), b"").unwrap();
    let config = d.path().join("file/config.toml");
    let (sim, _sd) = new_sim(|_| {});
    let h = service(&sim, &config, &[]);
    let before = feature(&h).get();
    let e = call(&h, "profile.rename", json!({"name": "New"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32004);
    sleep(S(1)).await;
    assert_eq!(feature(&h).get().name, before.name);
    h.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn export_import_round_trip_with_two_providers() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let deck = Fake::new("deck", Some(b"d"));
    theme.set(|s| s.part = Some(json!({"scope": "global"})));
    deck.set(|s| s.part = Some(json!({"pages": [1, 2]})));
    let t = start(
        Some("Work Mac"),
        &[theme.clone(), deck.clone()],
        |_| {},
        |_| {},
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Work Mac.m80profile");
    let f = fixture("ipc_profile_export.json");
    let mut params = f["params"].clone();
    params["path"] = json!(path.display().to_string());
    let r = call(&t, "profile.export", params).await.unwrap();
    assert_eq!(r["path"], json!(path.display().to_string()));
    assert_eq!(
        r["bytes"].as_u64(),
        Some(std::fs::metadata(&path).unwrap().len())
    );
    let archive: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        (archive["format"].clone(), archive["kind"].clone()),
        (json!(1), json!("m80profile"))
    );
    assert_eq!(archive["name"], "Work Mac");
    assert!(archive["exported_ms"].is_u64());
    assert_eq!(
        archive["parts"],
        json!({"theme": {"scope": "global"}, "deck": {"pages": [1, 2]}})
    );
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no temporary file left"
    );
    // change both, import: each provider gets its part back
    theme.set(|s| s.part = Some(json!({"scope": "this_computer"})));
    deck.set(|s| s.part = None);
    let r = call(
        &t,
        "profile.import",
        json!({"path": path.display().to_string(), "replace": true}),
    )
    .await
    .unwrap();
    assert_eq!(r, json!({"parts": ["deck", "theme"]}));
    assert_eq!(
        theme.get(|s| s.imported.clone()),
        [Some(json!({"scope": "global"}))]
    );
    assert_eq!(
        deck.get(|s| s.imported.clone()),
        [Some(json!({"pages": [1, 2]}))]
    );
    // the contract's archive: theme's part, none for deck (reset); unknown parts ignored
    let mut ex = fixture("archive_example.json");
    ex["parts"]["zzz_unknown"] = json!({"x": 1});
    let p2 = dir.path().join("example.m80profile");
    std::fs::write(&p2, serde_json::to_vec(&ex).unwrap()).unwrap();
    let f = fixture("ipc_profile_import.json");
    let mut params = f["params"].clone();
    params["path"] = json!(p2.display().to_string());
    assert_eq!(
        call(&t, "profile.import", params).await.unwrap(),
        f["result"]
    );
    assert_eq!(
        theme.get(|s| s.imported.last().cloned().unwrap()),
        Some(ex["parts"]["theme"].clone())
    );
    assert_eq!(
        deck.get(|s| s.imported.last().cloned().unwrap()),
        None,
        "no part: reset"
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn import_and_export_errors() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let deck = Fake::new("deck", Some(b"d"));
    let t = start(None, &[theme.clone(), deck.clone()], |_| {}, |_| {});
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("a.m80profile");
    std::fs::write(
        &good,
        serde_json::to_vec(&fixture("archive_example.json")).unwrap(),
    )
    .unwrap();
    let gp = good.display().to_string();
    // replace false (the fixture), absent
    let f = fixture("ipc_profile_import_error.json");
    let e = call(&t, "profile.import", f["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), f["error"]);
    let e = call(&t, "profile.import", json!({"path": gp}))
        .await
        .unwrap_err();
    assert_eq!((e.code, e.data), (-32602, Some(json!({"key": "replace"}))));
    // relative path, ill-typed path
    for p in [json!("a.m80profile"), json!(5)] {
        let e = call(&t, "profile.import", json!({"path": p, "replace": true}))
            .await
            .unwrap_err();
        assert_eq!(
            (e.code, e.data),
            (-32602, Some(json!({"key": "path"}))),
            "{p}"
        );
    }
    // not a profile
    let other = dir.path().join("theme.json");
    std::fs::write(&other, br#"{"format": 1, "kind": "m80theme"}"#).unwrap();
    let e = call(
        &t,
        "profile.import",
        json!({"path": other.display().to_string(), "replace": true}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        (e.code, e.data),
        (
            -32602,
            Some(json!({"key": "path", "reason": "not_a_profile"}))
        )
    );
    // unreadable, larger than 4 MiB
    let e = call(
        &t,
        "profile.import",
        json!({"path": dir.path().join("nope").display().to_string(), "replace": true}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, -32004);
    let big = dir.path().join("big.m80profile");
    std::fs::write(&big, vec![b' '; (4 << 20) + 1]).unwrap();
    let e = call(
        &t,
        "profile.import",
        json!({"path": big.display().to_string(), "replace": true}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, -32004);
    // a part refused: -32602 with every refusal, nothing applied
    deck.set(|s| s.refuse = Some("bad part".into()));
    let e = call(&t, "profile.import", json!({"path": gp, "replace": true}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32602);
    assert_eq!(
        e.data,
        Some(
            json!({"key": "path", "reason": "part", "errors": [{"part": "deck", "message": "bad part"}]})
        )
    );
    assert!(theme.get(|s| s.imported.is_empty()) && deck.get(|s| s.imported.is_empty()));
    // a provider cannot store its part: -32004, the ones before it stay applied
    deck.set(|s| {
        s.refuse = None;
        s.store_fail = Some("disk full".into());
    });
    let e = call(&t, "profile.import", json!({"path": gp, "replace": true}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32004);
    // `stats` (registered at start by the stats feature, before the fakes) applied its absent part:
    // the default layout, which it already had
    assert_eq!(e.data.unwrap()["applied"], json!(["stats", "theme"]));
    assert_eq!(theme.get(|s| s.imported.len()), 1);
    // export: relative, a directory, not writable
    for p in [
        json!("x.m80profile"),
        json!(dir.path().display().to_string()),
        json!(null),
    ] {
        let e = call(&t, "profile.export", json!({"path": p}))
            .await
            .unwrap_err();
        assert_eq!(
            (e.code, e.data),
            (-32602, Some(json!({"key": "path"}))),
            "{p}"
        );
    }
    let unwritable = dir.path().join("missing/dir/x.m80profile");
    let e = call(
        &t,
        "profile.export",
        json!({"path": unwritable.display().to_string()}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, -32004);
    assert!(!dir.path().join("missing").exists(), "no partial file");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn forget_on_device() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(
        Some("Work Mac"),
        &[theme],
        |_| {},
        |sim| {
            simprofile::seed(
                sim.root(),
                host(STUDIO),
                rev(REV_STUDIO),
                "Studio Mac",
                &[("theme", &section("paper"))],
            )
            .unwrap();
        },
    );
    let p = until(&t, "two profiles listed", |p| {
        p.synced && p.device_profiles.len() == 2
    })
    .await;
    assert_eq!(
        p.device_profiles[0].host_id, WORK,
        "this computer first (just used)"
    );
    let mut notes = feature(&t).subscribe_notes();
    let f = fixture("ipc_profile_forget.json");
    assert_eq!(
        call(&t, "profile.forget_on_device", f["params"].clone())
            .await
            .unwrap(),
        f["result"]
    );
    let p = feature(&t).get();
    assert_eq!(p.device_profiles.len(), 1, "refreshed by LIST");
    assert_eq!(
        notes.try_recv().unwrap().device_profiles.len(),
        1,
        "and notified"
    );
    assert!(simprofile::cached(t.sim.root(), &host(STUDIO)).is_none());
    // own id: the fixture's error
    let f = fixture("ipc_profile_forget_own_error.json");
    let e = call(&t, "profile.forget_on_device", f["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), f["error"]);
    // bad ids
    for bad in [
        json!("abc"),
        json!(format!("{STUDIO}00")),
        json!("zz".repeat(16)),
        json!(1),
    ] {
        let e = call(&t, "profile.forget_on_device", json!({"host_id": bad}))
            .await
            .unwrap_err();
        assert_eq!(
            (e.code, e.data),
            (-32602, Some(json!({"key": "host_id"}))),
            "{bad}"
        );
    }
    // not cached: device error 4
    let e = call(&t, "profile.forget_on_device", json!({"host_id": STUDIO}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32001);
    assert_eq!(e.data.unwrap()["device_code"], 4);
    // not linked
    t.sim.set_online(false);
    unlinked(&t).await;
    let e = call(&t, "profile.forget_on_device", json!({"host_id": STUDIO}))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32000);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn profile_notifications_on_subscribe_and_on_every_change() {
    let theme = Fake::new("theme", Some(&section("paper")));
    let t = start(Some("Work Mac"), &[theme], |_| {}, |_| {});
    synced(&t).await;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
    let task = feature(&t).subscribe(&t.h, "profile", tx).unwrap();
    let first: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
    assert_eq!(first["method"], "profile");
    assert_eq!(first["params"], get(&t).await);
    call(&t, "profile.rename", json!({"name": "Other"}))
        .await
        .unwrap();
    let mut names = vec![];
    timeout(S(60), async {
        while let Some(line) = rx.recv().await {
            let n: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(n["method"], "profile");
            names.push(n["params"]["name"].as_str().unwrap().to_string());
            if n["params"]["name"] == "Other" && n["params"]["synced"] == true {
                break;
            }
        }
    })
    .await
    .expect("notifications");
    assert!(names.iter().any(|n| n == "Other"));
    task.abort();
    t.t.shutdown().await;
}

// ------------------------------------------------------------------------------------------
// with the shared harness (no host id), and the seam

#[tokio::test]
async fn profile_get_answers() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let v = m80d::ipc::dispatch(&t.h, "profile.get", None)
        .await
        .unwrap();
    let want = fixture("ipc_profile_get.json")["result"].clone();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&v), keys(&want));
    assert_eq!(v["host_id"], "", "no link.host_id configured");
    let p = until(&t, "no host id", |p| p.error.is_some()).await;
    assert_eq!(p.error.unwrap().code, "no_host_id");
    t.shutdown().await;
}

/// The section-provider seam (`docs/contracts/profiles/README.md` "Seams"), as a consumer feature
/// (theme-host) reaches it from its `start`: through the service handle. Holds for the stub and for
/// profiles-host's implementation.
#[tokio::test]
async fn profile_sections_seam_is_reachable_through_the_handle() {
    use m80d::features::profile::{sections, SectionContent, SectionError, SectionProvider};
    use std::sync::Arc;

    struct Tst;
    impl SectionProvider for Tst {
        fn name(&self) -> &'static str {
            "tst_section"
        }
        fn max_bytes(&self) -> usize {
            64
        }
        fn build(&self) -> Result<Option<SectionContent>, SectionError> {
            Ok(None)
        }
    }

    let t = common::start(|_| {}, |_| {});
    let s = sections(&t.h).expect("the profile feature is registered");
    assert!(
        Arc::ptr_eq(&s, &sections(&t.h).unwrap()),
        "one registry per service"
    );
    s.register(Arc::new(Tst)).unwrap();
    assert!(s.names().contains(&"tst_section"));
    assert!(
        s.register(Arc::new(Tst)).is_err(),
        "a name is registered once"
    );
    let before = s.changed_count("tst_section");
    s.changed("tst_section"); // never blocks, never fails
    assert_eq!(s.changed_count("tst_section"), before + 1);
    t.shutdown().await;
}
