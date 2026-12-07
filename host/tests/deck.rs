//! deck (Quick Actions): the m80d feature against m80-sim with the profile and deck channels
//! (`docs/contracts/deck/README.md` "Acceptance tests", Service). Every action runs on the fake
//! executor and every icon on the fake renderer: no test starts a real program, posts a key event or
//! opens anything, and everything is written in the tests' own temporary directories.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Harness;
use m80_ipc::rpc::ErrorObject;
use m80_link::{Connector, LinkError};
use m80_proto::chan::control;
use m80_proto::chan::deck::{Ack, Input, InputEvent, StateSet};
use m80_proto::chan::profile::HostId;
use m80_proto::msg::ErrorCode;
use m80_proto::{from_hex, to_hex, Value as Cbor};
use m80_sim::chan::deck as simdeck;
use m80_sim::chan::profile as simprofile;
use m80_sim::{Faults, Sim, SimConfig};
use m80d::config::Config;
use m80d::feature::{BoxFuture, Feature};
use m80d::features::activity::activity;
use m80d::features::deck::codec;
use m80d::features::deck::exec::{Call, Executor, FakeExecutor, MediaKey, ProcessEnd, Script};
use m80d::features::deck::library::DeckLibrary;
use m80d::features::deck::render::{FakeRenderer, Renderer};
use m80d::features::deck::{
    actions, ActionType, ActionTypeInfo, InputEv, ParamError, RunCtx, RunOutcome, RunSource,
    StatePatch, StateSource,
};
use m80d::features::profile::{sections, ProfileFeature};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceHandle, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::time::{sleep, timeout, Instant};

/// Studio Mac, the computer of the fixtures' story.
const STUDIO: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> Value {
    let p = repo().join("docs/contracts/deck/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{name}: {e}")))
        .unwrap()
}

fn studio() -> HostId {
    HostId::from_hex(STUDIO).unwrap()
}

/// The user image of the story (its PNG).
fn story_png() -> (String, Vec<u8>) {
    let part = fixture("deck_part_example.json");
    let (hex, b64) = part["images"].as_object().unwrap().iter().next().unwrap();
    (
        hex.clone(),
        codec::b64_decode(b64.as_str().unwrap()).unwrap(),
    )
}

/// The story's stored configuration, live state, icon files and image in `<cfg>/deck/`, as the
/// service itself would have left them (rev 7, `lights` on).
fn write_story(cfg: &Path) {
    let dir = cfg.join("deck");
    std::fs::create_dir_all(dir.join("icons")).unwrap();
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let mut pages = fixture("ipc_deck_get.json")["result"]["pages"].clone();
    for b in pages
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|p| p["buttons"].as_array_mut().unwrap())
    {
        b["state"] = Value::Null;
    }
    let config = json!({"v": 1, "rev": 7, "pages": pages});
    std::fs::write(
        dir.join("config.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.join("state.json"),
        br#"{"v": 1, "buttons": {"lights": {"on": true}}}"#,
    )
    .unwrap();
    for (hex, rec) in fixture("icons.json").as_object().unwrap() {
        let bytes = from_hex(rec["hex"].as_str().unwrap()).unwrap();
        std::fs::write(dir.join("icons").join(hex), bytes).unwrap();
    }
    let (hex, png) = story_png();
    std::fs::write(dir.join("images").join(format!("{hex}.png")), png).unwrap();
}

#[derive(Default)]
struct Opts {
    /// The story is stored before the service starts.
    story: bool,
    /// No `link.host_id` (the profile cannot sync; no ACTIVE names this computer).
    no_host_id: bool,
    /// The simulator's HELLO capabilities (default: all).
    caps: Option<Vec<String>>,
    /// Extra config.toml text.
    config: String,
    /// The fake executor is not injected (the `[deck]` section decides).
    no_fake: bool,
    /// The simulator starts offline.
    offline: bool,
}

/// Service + simulator + the fakes, with a config directory of its own (so the deck store is on
/// disk, `<cfg>/deck/`).
struct T {
    t: Harness,
    fake: FakeExecutor,
    render: FakeRenderer,
    cfg: TempDir,
    _sim_sd: TempDir,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

fn config_text(o: &Opts) -> String {
    let mut s = String::new();
    if !o.no_host_id {
        s.push_str(&format!(
            "[link]\nhost_id = \"{STUDIO}\"\nhost_name = \"studio\"\n"
        ));
    }
    s.push_str(&o.config);
    s
}

fn new_sim(o: &Opts) -> (Sim, TempDir) {
    let sd = tempfile::tempdir().unwrap();
    let mut sc = SimConfig::new(sd.path());
    if let Some(c) = &o.caps {
        sc.caps = c.clone();
    }
    let sim = Sim::new(sc).unwrap();
    simprofile::start(&sim);
    if o.offline {
        sim.set_online(false);
    }
    (sim, sd)
}

fn launch(sim: &Sim, cfg: &Path, fake: &FakeExecutor, render: &FakeRenderer, o: &Opts) -> Harness {
    let config_path = cfg.join("config.toml");
    let mut c = Config::load(&config_path).expect("config.toml");
    let store = tempfile::tempdir().unwrap();
    c.plugins.store_dir = store.path().display().to_string();
    let mut ext = Extensions::default();
    if !o.no_fake {
        ext.insert::<Box<dyn Executor>>(Box::new(fake.clone()));
    }
    ext.insert::<Box<dyn Renderer>>(Box::new(render.clone()));
    ext.insert(DeckLibrary(
        std::fs::read(repo().join("docs/contracts/deck/fixtures/library_test.json")).unwrap(),
    ));
    let connector: Arc<dyn Connector> = sim.connector();
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config: c,
            config_path,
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
    Harness {
        sim: sim.clone(),
        service: Some(service),
        h,
        sd: tempfile::tempdir().unwrap(),
        store,
        private,
    }
}

fn start(o: Opts) -> T {
    let (sim, sd) = new_sim(&o);
    let cfg = tempfile::tempdir().unwrap();
    std::fs::write(cfg.path().join("config.toml"), config_text(&o)).unwrap();
    if o.story {
        write_story(cfg.path());
    }
    let fake = FakeExecutor::new();
    let render = FakeRenderer::new();
    let t = launch(&sim, cfg.path(), &fake, &render, &o);
    T {
        t,
        fake,
        render,
        cfg,
        _sim_sd: sd,
    }
}

impl T {
    /// Stops the service and starts a new one on the same configuration directory and simulator
    /// (a fresh fake renderer, the same fake executor).
    async fn restart(mut self) -> T {
        if let Some(s) = self.t.service.take() {
            s.shutdown().await;
        }
        let render = FakeRenderer::new();
        let t = launch(
            &self.t.sim,
            self.cfg.path(),
            &self.fake,
            &render,
            &Opts::default(),
        );
        T {
            t,
            fake: self.fake,
            render,
            cfg: self.cfg,
            _sim_sd: self._sim_sd,
        }
    }

    async fn stop(mut self) {
        if let Some(s) = self.t.service.take() {
            s.shutdown().await;
        }
    }

    fn deck_dir(&self) -> PathBuf {
        self.cfg.path().join("deck")
    }

    fn changed(&self) -> u64 {
        sections(&self.h).unwrap().changed_count("deck")
    }

    fn feature(&self) -> Arc<dyn Feature> {
        self.h
            .features()
            .iter()
            .find(|f| f.name() == "deck")
            .unwrap()
            .clone()
    }
}

async fn call(t: &Harness, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &Harness) -> Value {
    call(t, "deck.get", json!({})).await.unwrap()
}

/// Waits (bounded) until `deck.get` satisfies `pred`.
async fn until(t: &Harness, what: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let r = timeout(secs(600), async {
        loop {
            let v = get(t).await;
            if pred(&v) {
                return v;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    match r {
        Ok(v) => v,
        Err(_) => panic!("timed out waiting for: {what} (deck.get: {})", get(t).await),
    }
}

async fn delivered(t: &Harness) -> Value {
    until(t, "delivered", |v| v["delivery"]["state"] == "delivered").await
}

/// Waits until the simulator has sent an ACTIVE naming Studio Mac after the first `after` it sent;
/// returns how many it has sent. INPUT sent afterwards follows that ACTIVE on the link.
async fn ready(t: &Harness, after: usize) -> usize {
    t.sim_until("an ACTIVE naming this computer", |s| {
        s.ext_ref::<simprofile::ProfileState>().is_some_and(|p| {
            p.sent
                .iter()
                .skip(after)
                .any(|e| e.host_id == Some(studio()))
        })
    })
    .await;
    simprofile::sent(&t.sim).len()
}

/// Waits until press `press` has `n` ACKs; returns them.
async fn acks(t: &Harness, press: u64, n: usize) -> Vec<Ack> {
    t.sim_until("ACKs", |s| {
        s.ext_ref::<simdeck::DeckState>()
            .is_some_and(|d| d.acks.iter().filter(|a| a.msg.press == press).count() >= n)
    })
    .await;
    simdeck::acks_of(&t.sim, press)
}

/// The payload of a wire fixture as an ACK, with `press` (the press ids are the simulator's).
fn ack_fixture(name: &str, press: u64) -> Ack {
    let p = &fixture(name)["payload"];
    Ack {
        button: p["button"].as_str().unwrap().into(),
        press,
        ok: p["ok"].as_bool().unwrap(),
        reason: p.get("reason").and_then(Value::as_str).map(str::to_owned),
        running: p.get("running").and_then(Value::as_bool),
    }
}

fn err_of(e: ErrorObject) -> (i64, Value) {
    (e.code, e.data.unwrap_or(Value::Null))
}

/// `t_ms` and `ms` checked to be numbers (or null), then replaced (they depend on the clock).
fn loose(mut v: Value) -> Value {
    fn walk(v: &mut Value) {
        match v {
            Value::Object(m) => {
                for k in ["t_ms", "ms"] {
                    if let Some(x) = m.get(k) {
                        assert!(x.is_u64() || x.is_null(), "{k}: {x}");
                        if x.is_u64() {
                            m.insert(k.into(), json!("<n>"));
                        }
                    }
                }
                m.values_mut().for_each(walk);
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    v
}

fn log_entries(v: &Value) -> Vec<Value> {
    v["entries"].as_array().unwrap().clone()
}

async fn log(t: &Harness) -> Vec<Value> {
    log_entries(&call(t, "deck.log", json!({})).await.unwrap())
}

/// `deck.set` params for pages as `deck.get` gives them (the read-only members dropped).
fn set_params(pages: &Value) -> Value {
    let mut p = pages.clone();
    for b in p
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|p| p["buttons"].as_array_mut().unwrap())
    {
        let o = b.as_object_mut().unwrap();
        for k in ["icon", "imported", "state"] {
            o.remove(k);
        }
    }
    json!({ "pages": p })
}

fn button_mut<'a>(pages: &'a mut Value, id: &str) -> &'a mut Value {
    pages
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|p| p["buttons"].as_array_mut().unwrap())
        .find(|b| b["id"] == id)
        .unwrap()
}

fn button<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["pages"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["buttons"].as_array().unwrap())
        .find(|b| b["id"] == id)
        .unwrap_or_else(|| panic!("no button {id}"))
}

fn one_page(buttons: Value) -> Value {
    json!({"pages": [{"id": "main", "name": "Main", "cols": 4, "rows": 4, "buttons": buttons}]})
}

/// Waits for the first notification whose params have `member`.
async fn note(rx: &mut tokio::sync::mpsc::Receiver<String>, member: &str) -> Value {
    timeout(secs(60), async {
        while let Some(l) = rx.recv().await {
            let n: Value = serde_json::from_str(&l).unwrap();
            assert_eq!(n["method"], "deck");
            if n["params"].get(member).is_some() {
                return n["params"].clone();
            }
        }
        panic!("notifications ended");
    })
    .await
    .unwrap_or_else(|_| panic!("no {member} notification"))
}

// ------------------------------------------------------------------------------------------
// the stored story, deck.get, deck.set

#[tokio::test(start_paused = true)]
async fn the_story_is_served_rendered_nothing_and_reaches_the_keyboard_byte_for_byte() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    let v = delivered(&t).await;
    assert_eq!(v, fixture("ipc_deck_get.json")["result"]);
    assert_eq!(
        t.render.renders(),
        0,
        "an unchanged configuration renders nothing at start"
    );
    // the keyboard's section is section_example.json, its icons in /cache/icons/<hh>/<hex>
    let want = fixture("section_example.json");
    assert_eq!(
        to_hex(&simdeck::layout(&t.sim).unwrap()),
        want["cbor_hex"].as_str().unwrap()
    );
    for (hex, rec) in fixture("icons.json").as_object().unwrap() {
        let on_card = t
            .sim
            .root()
            .join(format!("cache/icons/{}/{hex}", &hex[..2]));
        assert_eq!(
            to_hex(&std::fs::read(&on_card).unwrap()),
            rec["hex"].as_str().unwrap(),
            "{}",
            rec["src"]
        );
    }
    // the provider's assets: every distinct icon once, its device path, size and local file
    let snap = t.h.feature::<ProfileFeature>().unwrap().snapshot();
    let assets = &snap.sections["deck"].content.assets;
    assert_eq!(assets.len(), 11);
    for a in assets {
        let hex = to_hex(&a.sha256);
        assert_eq!(a.remote, format!("/cache/icons/{}/{hex}", &hex[..2]));
        assert_eq!(a.local, t.deck_dir().join("icons").join(&hex));
        assert_eq!(a.size, std::fs::metadata(&a.local).unwrap().len());
    }
    assert_eq!(t.changed(), 0, "registering is not a change");
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn deck_set_of_the_fixture_gives_its_result_with_one_changed_and_identical_content_none() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let fx = fixture("ipc_deck_set.json");
    let r = call(&t, "deck.set", fx["params"].clone()).await.unwrap();
    assert_eq!(r, fx["result"]);
    assert_eq!(t.changed(), 1);
    assert_eq!(get(&t).await["rev"], 8);
    // identical content: no rev, no changed
    let again = call(&t, "deck.set", fx["params"].clone()).await.unwrap();
    assert_eq!(again["rev"], 8);
    assert_eq!(t.changed(), 1);
    // stored on disk
    let stored: Value =
        serde_json::from_slice(&std::fs::read(t.deck_dir().join("config.json")).unwrap()).unwrap();
    assert_eq!(stored["rev"], 8);
    assert_eq!(button(&stored, "term")["label"], "Shell");
    // the keyboard gets the new label
    until(&t, "delivered again", |v| {
        v["rev"] == 8 && v["delivery"]["state"] == "delivered"
    })
    .await;
    let layout = simdeck::layout_value(&t.sim).unwrap();
    let labels: Vec<String> = layout.get("pages").unwrap().as_array().unwrap()[0]
        .get("buttons")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b.get("label").and_then(Cbor::as_text).map(str::to_owned))
        .collect();
    assert!(labels.iter().any(|l| l == "Shell"), "{labels:?}");
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn every_error_fixture_gives_its_error_and_changes_nothing() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let before = get(&t).await;
    let config_before = std::fs::read(t.deck_dir().join("config.json")).unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(256);
    let task = t.feature().subscribe(&t.h, "deck", tx).unwrap();
    note(&mut rx, "rev").await;
    note(&mut rx, "delivery").await;
    for name in ["hue", "program", "overlap", "back"] {
        let fx = fixture(&format!("ipc_deck_set_error_{name}.json"));
        let e = call(&t, "deck.set", fx["params"].clone())
            .await
            .unwrap_err();
        assert_eq!(e.code, fx["error"]["code"].as_i64().unwrap(), "{name}");
        assert_eq!(e.data.clone().unwrap(), fx["error"]["data"], "{name}");
        assert_eq!(e.message, fx["error"]["message"], "{name}");
    }
    assert_eq!(get(&t).await, before);
    assert_eq!(t.changed(), 0, "no changed on an error");
    assert!(rx.try_recv().is_err(), "no notification on an error");
    task.abort();
    assert_eq!(
        std::fs::read(t.deck_dir().join("config.json")).unwrap(),
        config_before
    );
    // a new or changed action naming a missing program: reason "missing"
    let mut p = set_params(&before["pages"]);
    button_mut(&mut p["pages"], "term")["action"]["params"]["program"] =
        json!("/nonexistent/m80-deck-test/open");
    let e = call(&t, "deck.set", p).await.unwrap_err();
    assert_eq!(
        err_of(e),
        (
            -32602,
            json!({"key": "pages[0].buttons[1].action.params.program", "reason": "missing"})
        )
    );
    // the unchanged deploy action (its program is missing here) does not block other edits
    let mut p = set_params(&before["pages"]);
    button_mut(&mut p["pages"], "mute")["label"] = json!("Quiet");
    assert!(call(&t, "deck.set", p).await.is_ok());
    // ill-typed params name the param
    let e = call(&t, "deck.set", json!({"pages": "x"}))
        .await
        .unwrap_err();
    assert_eq!(err_of(e).1["key"], "pages");
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn labels_outside_the_glyph_set_reach_the_keyboard_as_question_marks() {
    let t = start(Opts::default());
    let cases = fixture("label_glyphs.json")["cases"]
        .as_array()
        .unwrap()
        .clone();
    let typed: Vec<&Value> = cases.iter().filter(|c| c["typed"] != "").collect();
    let buttons: Vec<Value> = typed
        .iter()
        .enumerate()
        .map(|(i, c)| {
            json!({"id": format!("b{i}"), "x": i % 4, "y": i / 4, "kind": "push",
                   "label": c["typed"]})
        })
        .collect();
    call(&t, "deck.set", one_page(json!(buttons)))
        .await
        .unwrap();
    let v = delivered(&t).await;
    let layout = simdeck::layout_value(&t.sim).unwrap();
    let on_card = layout.get("pages").unwrap().as_array().unwrap()[0]
        .get("buttons")
        .unwrap()
        .as_array()
        .unwrap()
        .to_vec();
    for (i, c) in typed.iter().enumerate() {
        let id = format!("b{i}");
        assert_eq!(
            button(&v, &id)["label"],
            c["typed"],
            "deck.get keeps what was typed"
        );
        let b = on_card
            .iter()
            .find(|b| b.get("id").and_then(Cbor::as_text) == Some(id.as_str()))
            .unwrap();
        assert_eq!(
            b.get("label").and_then(Cbor::as_text).unwrap(),
            c["built"].as_str().unwrap(),
            "{}",
            c["typed"]
        );
    }
    t.stop().await;
}

// ------------------------------------------------------------------------------------------
// icons

fn m80i(path: &Path) -> (u16, u16, u8) {
    let b = std::fs::read(path).unwrap();
    assert_eq!(&b[..4], b"M80I");
    (
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8],
    )
}

#[tokio::test(start_paused = true)]
async fn icons_are_rendered_at_their_size_and_format_cached_and_not_again_after_a_restart() {
    let t = start(Opts::default());
    let img = tempfile::tempdir().unwrap();
    let rgba = img.path().join("cover.png");
    std::fs::write(
        &rgba,
        codec::png_rgba(64, 32, &vec![[200, 10, 10, 255]; 64 * 32]),
    )
    .unwrap();
    let rgb = img.path().join("photo.png");
    std::fs::write(&rgb, codec::png_rgb(64, 32, &vec![[10, 200, 10]; 64 * 32])).unwrap();
    let (rgba_s, rgb_s) = (rgba.to_str().unwrap(), rgb.to_str().unwrap());
    let r = call(
        &t,
        "deck.set",
        one_page(json!([
            {"id": "lib", "x": 0, "y": 0, "kind": "push", "label": "Play", "icon_src": "lib:lucide/play"},
            {"id": "alpha", "x": 1, "y": 0, "kind": "push", "icon_src": rgba_s},
            {"id": "opaque", "x": 2, "y": 0, "kind": "push", "icon_src": rgb_s},
            {"id": "fill", "x": 0, "y": 1, "w": 2, "kind": "push", "icon_src": rgba_s, "icon_fill": true}
        ])),
    )
    .await
    .unwrap();
    let icon = |v: &Value, id: &str| -> PathBuf {
        let hex = button(v, id)["icon"].as_str().unwrap().to_owned();
        t.deck_dir().join("icons").join(hex)
    };
    assert_eq!(
        m80i(&icon(&r, "lib")),
        (36, 36, 2),
        "library icon: glyph size, fmt 2"
    );
    assert_eq!(m80i(&icon(&r, "alpha")), (36, 36, 1), "transparency: fmt 1");
    assert_eq!(m80i(&icon(&r, "opaque")), (36, 36, 0), "opaque: fmt 0");
    // grid.json: on 4 x 4 a cell is 103 px, the gap 12, so a 2 x 1 body is 218 x 103
    assert_eq!(
        m80i(&icon(&r, "fill")),
        (218, 103, 1),
        "fill: the body of a 2 x 1 span"
    );
    // images given by path are stored as img:<sha256 of the PNG>
    let src = button(&r, "alpha")["icon_src"].as_str().unwrap().to_owned();
    let hex = src.strip_prefix("img:").unwrap();
    let png = std::fs::read(t.deck_dir().join("images").join(format!("{hex}.png"))).unwrap();
    assert_eq!(codec::hex(&codec::sha256(&png)), hex);
    assert_eq!(
        button(&r, "fill")["icon_src"],
        json!(src),
        "the same file, one image"
    );
    let renders = t.render.renders();
    // the same configuration again (by img:): nothing rendered
    call(&t, "deck.set", set_params(&r["pages"])).await.unwrap();
    assert_eq!(t.render.renders(), renders);
    // another grid size: rendered again, at the new glyph size
    let mut p = set_params(&r["pages"]);
    p["pages"][0]["cols"] = json!(3);
    p["pages"][0]["rows"] = json!(3);
    let r3 = call(&t, "deck.set", p).await.unwrap();
    assert!(t.render.renders() > renders);
    assert_eq!(m80i(&icon(&r3, "lib")), (48, 48, 2));
    // a restart renders nothing and removes the files the configuration no longer references
    let t = t.restart().await;
    assert_eq!(t.render.renders(), 0);
    let mut files: Vec<String> = std::fs::read_dir(t.deck_dir().join("icons"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let mut want: Vec<String> = ["lib", "alpha", "opaque", "fill"]
        .iter()
        .map(|id| button(&r3, id)["icon"].as_str().unwrap().to_owned())
        .collect();
    want.sort();
    want.dedup();
    files.sort();
    assert_eq!(files, want);
    t.stop().await;
}

#[tokio::test]
async fn icons_search_and_preview() {
    let t = start(Opts::default());
    for f in [
        "ipc_deck_icons_search.json",
        "ipc_deck_icons_search_empty.json",
    ] {
        let fx = fixture(f);
        assert_eq!(
            call(&t, "deck.icons.search", fx["params"].clone())
                .await
                .unwrap(),
            fx["result"],
            "{f}"
        );
    }
    let e = call(&t, "deck.icons.search", json!({"q": "x", "limit": 201}))
        .await
        .unwrap_err();
    assert_eq!(err_of(e), (-32602, json!({"key": "limit"})));
    let fx = fixture("ipc_deck_icons_preview.json");
    let r = call(&t, "deck.icons.preview", fx["params"].clone())
        .await
        .unwrap();
    assert_eq!(r["tint"], fx["result"]["tint"]);
    let png = codec::b64_decode(r["png_base64"].as_str().unwrap()).unwrap();
    assert_eq!(codec::png_header(&png).map(|h| (h.0, h.1)), Some((40, 40)));
    let d = tempfile::tempdir().unwrap();
    let photo = d.path().join("p.png");
    std::fs::write(&photo, codec::png_rgb(30, 20, &vec![[1, 2, 3]; 600])).unwrap();
    let r = call(
        &t,
        "deck.icons.preview",
        json!({"src": photo.to_str().unwrap(), "size": 24}),
    )
    .await
    .unwrap();
    assert_eq!(r["tint"], false);
    let png = codec::b64_decode(r["png_base64"].as_str().unwrap()).unwrap();
    assert_eq!(codec::png_header(&png).map(|h| (h.0, h.1)), Some((24, 24)));
    let cases = [
        (
            json!({"src": "lib:lucide/play", "size": 7}),
            json!({"key": "size"}),
        ),
        (
            json!({"src": "lib:lucide/play", "size": 153}),
            json!({"key": "size"}),
        ),
        (
            json!({"src": "lib:nope", "size": 40}),
            json!({"key": "src", "reason": "unknown_icon"}),
        ),
        (
            json!({"src": format!("img:{}", "a".repeat(64)), "size": 40}),
            json!({"key": "src", "reason": "missing"}),
        ),
        (
            json!({"src": "rel.png", "size": 40}),
            json!({"key": "src", "reason": "absolute"}),
        ),
        (
            json!({"src": "/nonexistent/m80-deck-test.png", "size": 40}),
            json!({"key": "src", "reason": "unreadable"}),
        ),
    ];
    for (p, data) in cases {
        let e = call(&t, "deck.icons.preview", p.clone()).await.unwrap_err();
        assert_eq!(err_of(e), (-32602, data), "{p}");
    }
    t.stop().await;
}

// ------------------------------------------------------------------------------------------
// actions and the registry

/// A plugin type standing in for the plugin runtime's: the weather plugin of the fixtures.
#[derive(Default)]
struct Weather {
    runs: Mutex<Vec<RunCtx>>,
    inputs: Mutex<Vec<(String, InputEv)>>,
    fail: Mutex<Option<String>>,
    panic: Mutex<bool>,
}

impl ActionType for Weather {
    fn info(&self) -> ActionTypeInfo {
        let t = &fixture("ipc_deck_actions_plugin.json")["result"]["types"][7];
        ActionTypeInfo {
            id: "weather.refresh".into(),
            name: t["name"].as_str().unwrap().into(),
            plugin: "weather".into(),
            params: t["params"].clone(),
            state: StateSource::Reported,
        }
    }
    fn validate(&self, params: &Value) -> Result<(), ParamError> {
        match params.get("city").and_then(Value::as_str) {
            Some(c) if !c.is_empty() => Ok(()),
            _ => Err(ParamError {
                key: "city".into(),
                message: "a city is required".into(),
            }),
        }
    }
    fn run<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        ctx: RunCtx,
        _params: &'a Value,
    ) -> BoxFuture<'a, RunOutcome> {
        self.runs.lock().unwrap().push(ctx);
        let fail = self.fail.lock().unwrap().clone();
        let panic = *self.panic.lock().unwrap();
        Box::pin(async move {
            assert!(
                !panic,
                "the weather plugin broke (a test of a panicking plugin type)"
            );
            match fail {
                Some(d) => RunOutcome::Failed(d),
                None => RunOutcome::Ok,
            }
        })
    }
    fn on_input(&self, _h: &ServiceHandle, button: &str, ev: InputEv) {
        self.inputs.lock().unwrap().push((button.into(), ev));
    }
}

#[tokio::test]
async fn deck_actions_lists_built_ins_then_plugin_types_and_deck_set_validates_them() {
    let t = start(Opts::default());
    assert_eq!(
        call(&t, "deck.actions", json!({})).await.unwrap(),
        fixture("ipc_deck_actions.json")["result"]
    );
    actions(&t.h)
        .unwrap()
        .register(Arc::new(Weather::default()))
        .unwrap();
    assert_eq!(
        call(&t, "deck.actions", json!({})).await.unwrap(),
        fixture("ipc_deck_actions_plugin.json")["result"]
    );
    let b = |params: Value| {
        one_page(
            json!([{"id": "wx", "x": 0, "y": 0, "kind": "push", "label": "Weather",
                         "action": {"type": "weather.refresh", "params": params}}]),
        )
    };
    let e = call(&t, "deck.set", b(json!({"city": ""})))
        .await
        .unwrap_err();
    assert_eq!(
        err_of(e),
        (
            -32602,
            json!({"key": "pages[0].buttons[0].action.params.city"})
        )
    );
    assert!(call(&t, "deck.set", b(json!({"city": "Oslo"})))
        .await
        .is_ok());
    t.stop().await;
}

// ------------------------------------------------------------------------------------------
// deck.test, deck.log

#[tokio::test(start_paused = true)]
async fn deck_test_fixtures_and_errors() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let fx = fixture("ipc_deck_test.json");
    let r = call(&t, "deck.test", fx["params"].clone()).await.unwrap();
    assert_eq!(loose(r), loose(fx["result"].clone()));
    assert_eq!(
        t.fake.calls()[0].argv().unwrap(),
        ["/usr/bin/open", "-a", "Terminal"]
    );
    // a command that prints nope and exits 1 (the person chose /bin/sh as the program and gave it
    // its arguments; the fake runs nothing)
    t.fake
        .script("/bin/sh", Script::exit(1).printing(b"nope\n"));
    let fx = fixture("ipc_deck_test_failed.json");
    let r = call(&t, "deck.test", fx["params"].clone()).await.unwrap();
    assert_eq!(loose(r), loose(fx["result"].clone()));
    let last = t.fake.calls().pop().unwrap();
    assert_eq!(
        last.argv().unwrap(),
        ["/bin/sh", "-c", "echo nope >&2; exit 1"],
        "the argument vector as configured, exactly"
    );
    // errors
    let e = call(
        &t,
        "deck.test",
        json!({"action": {"type": "command", "params": {"program": "rel"}}}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err_of(e),
        (
            -32602,
            json!({"key": "action.params.program", "reason": "absolute"})
        )
    );
    let e = call(
        &t,
        "deck.test",
        json!({"action": {"type": "text", "params": {"text": "x"}}, "button": "term"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err_of(e), (-32602, json!({"key": "button"})));
    // a type that is not available is refused
    let r = call(
        &t,
        "deck.test",
        json!({"action": {"type": "weather.refresh", "params": {"city": "Oslo"}}}),
    )
    .await
    .unwrap();
    assert_eq!(
        r,
        json!({"ok": false, "result": "refused", "detail": "action not available", "ms": null, "log": ""})
    );
    // deck.test is never refused because the computer is locked
    t.fake.set_locked(true);
    let r = call(
        &t,
        "deck.test",
        json!({"action": {"type": "text", "params": {"text": "Best,\nSam"}}}),
    )
    .await
    .unwrap();
    assert_eq!(r["result"], "ok");
    assert_eq!(
        t.fake.calls().pop().unwrap(),
        Call::Text("Best,\nSam".into())
    );
    // a failing multi keeps the last 4096 bytes of its steps' output
    t.fake
        .script("/bin/ls", Script::exit(0).printing(&[b'a'; 3000]));
    t.fake
        .script("/bin/cat", Script::exit(2).printing(&[b'b'; 3000]));
    let r = call(
        &t,
        "deck.test",
        json!({"action": {"type": "multi", "params": {"steps": [
            {"type": "command", "params": {"program": "/bin/ls"}},
            {"type": "command", "params": {"program": "/bin/cat"}}]}}}),
    )
    .await
    .unwrap();
    assert_eq!(r["detail"], "step 2: exit code 2");
    let out = r["log"].as_str().unwrap();
    assert_eq!(out.len(), 4096);
    assert!(out.ends_with(&"b".repeat(3000)));
    // a run longer than 10 s: answered "still running", logged when it ends
    t.fake.set_locked(false);
    t.fake
        .script("/usr/bin/true", Script::exit(0).after(secs(15)));
    let r = call(
        &t,
        "deck.test",
        json!({"action": {"type": "command", "params": {"program": "/usr/bin/true"}}}),
    )
    .await
    .unwrap();
    assert_eq!(
        r,
        json!({"ok": true, "result": "ok", "detail": "still running", "ms": null, "log": ""})
    );
    sleep(secs(10)).await;
    let first = log(&t).await.remove(0);
    assert_eq!(
        (first["result"].clone(), first["source"].clone()),
        (json!("ok"), json!("test"))
    );
    assert!(first["ms"].as_u64().unwrap() >= 15_000);
    t.stop().await;
}

#[tokio::test]
async fn deck_log_keeps_500_across_a_restart_and_log_clear_removes_them() {
    let t = start(Opts::default());
    let text = json!({"action": {"type": "text", "params": {"text": "x"}}});
    for _ in 0..501 {
        call(&t, "deck.test", text.clone()).await.unwrap();
    }
    let all = log_entries(&call(&t, "deck.log", json!({"limit": 500})).await.unwrap());
    assert_eq!(all.len(), 500);
    assert_eq!(log(&t).await.len(), 200, "the default limit");
    let t = t.restart().await;
    let again = log_entries(&call(&t, "deck.log", json!({"limit": 500})).await.unwrap());
    assert_eq!(again, all, "the last 500, newest first, across a restart");
    for bad in [
        json!({"limit": 0}),
        json!({"limit": 501}),
        json!({"limit": "x"}),
    ] {
        let e = call(&t, "deck.log", bad).await.unwrap_err();
        assert_eq!(err_of(e), (-32602, json!({"key": "limit"})));
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
    let task = t.feature().subscribe(&t.h, "deck", tx).unwrap();
    let fx = fixture("ipc_deck_log_clear.json");
    assert_eq!(
        call(&t, "deck.log_clear", json!({})).await.unwrap(),
        fx["result"]
    );
    assert!(log(&t).await.is_empty());
    assert!(!t.deck_dir().join("log.jsonl").exists());
    assert_eq!(
        note(&mut rx, "log_cleared").await,
        json!({"log_cleared": true})
    );
    task.abort();
    t.stop().await;
}

// ------------------------------------------------------------------------------------------
// notifications and delivery

#[tokio::test(start_paused = true)]
async fn notifications_on_subscribe_and_delivery_waiting_sending_delivered() {
    let t = start(Opts {
        offline: true,
        ..Opts::default()
    });
    until(&t, "waiting", |v| v["delivery"]["state"] == "waiting").await;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(256);
    let task = t.feature().subscribe(&t.h, "deck", tx).unwrap();
    let mut next = || {
        let line = rx.try_recv().unwrap();
        let n: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(n["method"], "deck");
        n["params"].clone()
    };
    assert_eq!(next(), json!({"rev": 0}), "rev first");
    assert_eq!(
        next(),
        json!({"delivery": {"state": "waiting", "message": null}}),
        "then delivery"
    );
    call(
        &t,
        "deck.set",
        one_page(json!([{"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"}])),
    )
    .await
    .unwrap();
    t.sim.set_online(true);
    let mut states = vec![];
    timeout(secs(600), async {
        while let Some(l) = rx.recv().await {
            let n: Value = serde_json::from_str(&l).unwrap();
            if let Some(r) = n["params"].get("rev") {
                states.push(format!("rev {r}"));
            }
            if let Some(d) = n["params"].get("delivery") {
                states.push(d["state"].as_str().unwrap().to_owned());
                if d["state"] == "sending" {
                    assert_eq!(n["params"], fixture("ipc_deck_notification_delivery.json"));
                }
                if d["state"] == "delivered" {
                    break;
                }
            }
        }
    })
    .await
    .expect("delivered");
    assert_eq!(states, ["rev 1", "sending", "delivered"]);
    task.abort();
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn delivery_unsupported_without_the_deck_capability() {
    let caps: Vec<String> = m80_sim::chan::default_caps()
        .into_iter()
        .filter(|c| c != "deck")
        .collect();
    let t = start(Opts {
        caps: Some(caps),
        ..Opts::default()
    });
    t.linked(1).await;
    call(
        &t,
        "deck.set",
        one_page(json!([{"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"}])),
    )
    .await
    .unwrap();
    until(&t, "unsupported", |v| {
        v["delivery"] == json!({"state": "unsupported", "message": null})
    })
    .await;
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn delivery_failed_with_the_profile_features_error() {
    let t = start(Opts::default());
    t.sim.update(|s| s.sd.absent = true);
    call(
        &t,
        "deck.set",
        one_page(json!([{"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"}])),
    )
    .await
    .unwrap();
    let v = until(&t, "failed", |v| v["delivery"]["state"] == "failed").await;
    let p = t.h.feature::<ProfileFeature>().unwrap().get();
    assert_eq!(
        v["delivery"]["message"].as_str(),
        p.error.as_ref().map(|e| e.message.as_str())
    );
    assert!(v["delivery"]["message"].is_string());
    t.stop().await;
}

// ------------------------------------------------------------------------------------------
// import and export

fn archive(dir: &Path, part: &Value) -> PathBuf {
    let p = dir.join(format!(
        "a{}.m80profile",
        &codec::hex(&codec::sha256(part.to_string().as_bytes()))[..16]
    ));
    let v = json!({"format": 1, "kind": "m80profile", "name": "Studio Mac", "exported_ms": 1,
                   "parts": {"deck": part}});
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    p
}

async fn import(t: &Harness, path: &Path) -> Result<Value, ErrorObject> {
    call(
        t,
        "profile.import",
        json!({"path": path.to_str().unwrap(), "replace": true}),
    )
    .await
}

#[tokio::test(start_paused = true)]
async fn export_import_and_the_imported_marks() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("studio.m80profile");
    call(&t, "profile.export", json!({"path": out.to_str().unwrap()}))
        .await
        .unwrap();
    let a: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let part = fixture("deck_part_example.json");
    assert_eq!(
        a["parts"]["deck"], part,
        "export() of the story is deck_part_example.json"
    );

    // check_import refuses, changing nothing
    let before = get(&t).await;
    let (hex, _) = story_png();
    let mut missing = part.clone();
    missing["images"] = json!({});
    let mut bad_hash = part.clone();
    bad_hash["images"] = json!({ "b".repeat(64): part["images"][&hex].clone() });
    bad_hash["pages"][0]["buttons"][5]["icon_src"] = json!(format!("img:{}", "b".repeat(64)));
    let mut bad_button = part.clone();
    bad_button["pages"][0]["buttons"][2]["hue"] = json!(9);
    for (what, p) in [
        ("missing image", missing),
        ("bad hash", bad_hash),
        ("bad button", bad_button),
    ] {
        let e = import(&t, &archive(d.path(), &p)).await.unwrap_err();
        assert_eq!(e.code, -32602, "{what}");
        let data = e.data.unwrap();
        assert_eq!(data["reason"], "part", "{what}");
        assert_eq!(data["errors"][0]["part"], "deck", "{what}: {data}");
    }
    assert_eq!(get(&t).await, before, "nothing changed");

    // apply_import gives ipc_deck_get_imported.json (delivery aside)
    import(&t, &archive(d.path(), &part)).await.unwrap();
    let mut v = get(&t).await;
    let mut want = fixture("ipc_deck_get_imported.json")["result"].clone();
    v["delivery"] = Value::Null;
    want["delivery"] = Value::Null;
    assert_eq!(v, want);
    let v = delivered(&t).await;

    // deck.set keeps a mark unless confirmed or the action changed
    let mut p = set_params(&v["pages"]);
    button_mut(&mut p["pages"], "term")["imported"] = json!(false);
    button_mut(&mut p["pages"], "mute")["action"]["params"]["keys"] = json!(["meta", "m"]);
    button_mut(&mut p["pages"], "lock")["imported"] = json!(true); // never sets a mark
    let r = call(&t, "deck.set", p).await.unwrap();
    assert_eq!(button(&r, "term")["imported"], false, "confirmed");
    assert_eq!(button(&r, "mute")["imported"], false, "action changed");
    assert_eq!(button(&r, "lock")["imported"], true, "kept");
    assert_eq!(
        button(&r, "lights")["imported"],
        true,
        "kept without the member"
    );
    // deck.test with the button and its action clears the mark, whatever the outcome
    let lock_action = button(&r, "lock")["action"].clone();
    t.fake.fail_keys(Some("needs Accessibility permission"));
    let res = call(
        &t,
        "deck.test",
        json!({"action": lock_action, "button": "lock"}),
    )
    .await
    .unwrap();
    assert_eq!(res["result"], "failed");
    assert_eq!(button(&get(&t).await, "lock")["imported"], false);
    t.stop().await;
}

// ------------------------------------------------------------------------------------------
// the recorder from config.toml

#[tokio::test]
async fn the_record_executor_is_chosen_by_the_deck_section() {
    let d = tempfile::tempdir().unwrap();
    let rec = d.path().join("record.jsonl");
    let t = start(Opts {
        no_fake: true,
        config: format!(
            "\n[deck]\nexecutor = \"record\"\nrecord_file = \"{}\"\n",
            rec.display()
        ),
        ..Opts::default()
    });
    let r = call(
        &t,
        "deck.test",
        json!({"action": {"type": "command", "params": {"program": "/usr/bin/false"}}}),
    )
    .await
    .unwrap();
    assert_eq!(
        r["detail"], "exit code 1",
        "the recorder fails a program named false (and runs nothing)"
    );
    let line: Value = serde_json::from_str(
        std::fs::read_to_string(&rec)
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(line["op"], "command");
    assert_eq!(line["argv"], json!(["/usr/bin/false"]));
    std::fs::write(d.path().join("record.jsonl.locked"), b"").unwrap();
    let r = call(
        &t,
        "deck.test",
        json!({"action": {"type": "open", "params": {"target": "https://studio.example"}}}),
    )
    .await
    .unwrap();
    assert_eq!(r["result"], "ok", "deck.test is not refused while locked");
    assert!(t.fake.calls().is_empty(), "the fake is not in use");
    t.stop().await;
}

// ==========================================================================================
// presses (the simulator is the keyboard)

#[tokio::test(start_paused = true)]
async fn an_up_runs_the_action_once_long_then_up_once_and_cancel_nothing() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    let a = acks(&t, press, 1).await;
    assert_eq!(
        a,
        [ack_fixture("ack_ok.json", press)],
        "deck_ack_ok, press aside"
    );
    assert_eq!(
        t.fake
            .calls()
            .iter()
            .filter_map(Call::argv)
            .collect::<Vec<_>>(),
        [["/usr/bin/open", "-a", "Terminal"]],
        "the exact argv, once"
    );
    let first = log(&t).await.remove(0);
    assert_eq!(
        (
            first["button"].clone(),
            first["source"].clone(),
            first["result"].clone()
        ),
        (json!("term"), json!("press"), json!("ok"))
    );
    // long, then up: one run, at long
    t.fake.clear();
    let press = simdeck::long_press(&t.sim, "mute").await.unwrap();
    acks(&t, press, 1).await;
    sleep(Duration::from_millis(500)).await;
    assert_eq!(
        t.fake.calls(),
        [Call::Hotkey(vec![
            "shift".into(),
            "meta".into(),
            "m".into()
        ])]
    );
    assert_eq!(simdeck::acks_of(&t.sim, press).len(), 1);
    assert_eq!(log(&t).await[0]["source"], "long");
    // cancel: nothing
    t.fake.clear();
    let press = simdeck::cancelled_press(&t.sim, "term").await.unwrap();
    sleep(secs(3)).await;
    assert!(t.fake.calls().is_empty());
    assert!(simdeck::acks_of(&t.sim, press).is_empty());
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn every_refusal_in_order_with_its_reason_and_log_entry() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    // a button without an action and one whose type is not available
    let mut p = set_params(&get(&t).await["pages"]);
    p["pages"][0]["buttons"].as_array_mut().unwrap().extend([
        json!({"id": "bare", "x": 0, "y": 2, "kind": "push", "label": "Bare"}),
        json!({"id": "wx", "x": 1, "y": 2, "kind": "push", "label": "Weather",
               "action": {"type": "weather.refresh", "params": {"city": "Oslo"}}}),
    ]);
    call(&t, "deck.set", p).await.unwrap();
    until(&t, "delivered", |v| {
        v["rev"] == 8 && v["delivery"]["state"] == "delivered"
    })
    .await;

    let refusal = |a: &[Ack]| (a.len(), a[0].ok, a[0].reason.clone());
    let s = |x: &str| Some(x.to_string());
    // not configured
    let press = simdeck::next_press(&t.sim);
    simdeck::input(
        &t.sim,
        Input {
            page: "main".into(),
            button: "ghost".into(),
            ev: InputEvent::Up,
            t_ms: 1,
            press,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        refusal(&acks(&t, press, 1).await),
        (1, false, s("not configured"))
    );
    // a folder: ignored, no ACK, no log entry
    let n = log(&t).await.len();
    let press = simdeck::press(&t.sim, "more").await.unwrap();
    sleep(secs(3)).await;
    assert!(simdeck::acks_of(&t.sim, press).is_empty());
    assert_eq!(log(&t).await.len(), n);
    // no action (checked before the lock)
    t.fake.set_locked(true);
    let press = simdeck::press(&t.sim, "bare").await.unwrap();
    assert_eq!(
        refusal(&acks(&t, press, 1).await),
        (1, false, s("no action"))
    );
    // locked: every button
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    assert_eq!(
        acks(&t, press, 1).await,
        [ack_fixture("ack_refused.json", press)]
    );
    let press = simdeck::press(&t.sim, "play").await.unwrap();
    assert_eq!(
        refusal(&acks(&t, press, 1).await),
        (1, false, s("computer locked"))
    );
    t.fake.set_locked(false);
    // still running
    t.fake.script(
        "/Users/studio/bin/deploy.sh",
        Script::exit(0).after(secs(5)),
    );
    let first = simdeck::press(&t.sim, "deploy").await.unwrap();
    sleep(Duration::from_millis(100)).await;
    let press = simdeck::press(&t.sim, "deploy").await.unwrap();
    assert_eq!(
        refusal(&acks(&t, press, 1).await),
        (1, false, s("still running"))
    );
    acks(&t, first, 2).await;
    // not available
    let press = simdeck::press(&t.sim, "wx").await.unwrap();
    assert_eq!(
        refusal(&acks(&t, press, 1).await),
        (1, false, s("not available"))
    );
    // the log keeps the full detail, result refused, ms null
    let entries = log(&t).await;
    let refused: Vec<(Value, Value)> = entries
        .iter()
        .filter(|e| e["result"] == "refused")
        .map(|e| (e["button"].clone(), e["detail"].clone()))
        .collect();
    assert_eq!(
        refused,
        [
            (json!("wx"), json!("action not available")),
            (json!("deploy"), json!("still running")),
            (json!("play"), json!("computer locked")),
            (json!("term"), json!("computer locked")),
            (json!("bare"), json!("no action")),
            (json!("ghost"), json!("not configured")),
        ]
    );
    assert!(entries
        .iter()
        .filter(|e| e["result"] == "refused")
        .all(|e| e["ms"].is_null() && e["ok"] == false));
    assert_eq!(
        entries.iter().find(|e| e["button"] == "ghost").unwrap()["page"],
        "main",
        "an unknown id's entry has the page the keyboard named"
    );
    assert!(
        t.fake.lock_samples() >= 3,
        "the lock is sampled at the run events"
    );
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn an_imported_button_is_refused_until_tested_here() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let n = ready(&t, 0).await;
    let d = tempfile::tempdir().unwrap();
    import(&t, &archive(d.path(), &fixture("deck_part_example.json")))
        .await
        .unwrap();
    until(&t, "imported delivered", |v| {
        v["rev"] == 8 && v["delivery"]["state"] == "delivered"
    })
    .await;
    // the section is the story's (the marks are not in it): no new activation, the session goes on;
    // the cleared live state was reset on the keyboard
    assert_eq!(simprofile::sent(&t.sim).len(), n);
    t.sim_until("lights reset", |s| {
        s.ext_ref::<simdeck::DeckState>().is_some_and(|d| {
            d.state_sets
                .iter()
                .any(|r| r.msg.button == "lights" && r.msg.on == Some(None))
        })
    })
    .await;
    t.fake.set_locked(true);
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    let a = acks(&t, press, 1).await;
    assert_eq!(
        a[0].reason.as_deref(),
        Some("not tested here"),
        "checked before the lock"
    );
    assert_eq!(log(&t).await[0]["detail"], "not tested on this computer");
    t.fake.set_locked(false);
    assert!(t.fake.calls().is_empty(), "nothing ran");
    let term = button(&get(&t).await, "term")["action"].clone();
    call(&t, "deck.test", json!({"action": term, "button": "term"}))
        .await
        .unwrap();
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    assert!(acks(&t, press, 1).await[0].ok, "runs once tested here");
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_run_of_3_s_is_acked_running_at_2_s_then_finally() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    t.fake.script(
        "/Users/studio/bin/deploy.sh",
        Script::exit(0).after(secs(3)),
    );
    let t0 = Instant::now();
    let press = simdeck::press(&t.sim, "deploy").await.unwrap();
    let first = acks(&t, press, 1).await;
    let at_running = t0.elapsed();
    assert_eq!(first, [ack_fixture("ack_running.json", press)]);
    assert!(
        at_running >= secs(2) && at_running < Duration::from_millis(2900),
        "{at_running:?}"
    );
    let both = acks(&t, press, 2).await;
    assert!(t0.elapsed() >= secs(3), "{:?}", t0.elapsed());
    let mut ok = ack_fixture("ack_ok.json", press);
    ok.button = "deploy".into();
    assert_eq!(both[1], ok);
    let e = log(&t).await.remove(0);
    assert!(e["ms"].as_u64().unwrap() >= 3000);
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_failing_command_acks_program_error_and_logs_exit_code_1() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(256);
    let task = t.feature().subscribe(&t.h, "deck", tx).unwrap();
    t.fake.script(
        "/Users/studio/bin/deploy.sh",
        Script::exit(1).after(Duration::from_millis(2310)),
    );
    let press = simdeck::press(&t.sim, "deploy").await.unwrap();
    let a = acks(&t, press, 2).await;
    assert_eq!(a[0], ack_fixture("ack_running.json", press));
    assert_eq!(
        a[1],
        ack_fixture("ack_reason.json", press),
        "the keyboard's reason"
    );
    let e = log(&t).await.remove(0);
    assert_eq!(e["detail"], "exit code 1", "the log keeps the code");
    // each INPUT is notified, then the result is the entry (ipc_deck_notification_result.json,
    // clock aside)
    assert_eq!(
        note(&mut rx, "input").await,
        json!({"input": {"page": "main", "button": "deploy", "ev": "down", "press": press}})
    );
    assert_eq!(
        note(&mut rx, "input").await,
        json!({"input": {"page": "main", "button": "deploy", "ev": "up", "press": press}})
    );
    assert_eq!(
        loose(note(&mut rx, "result").await),
        loose(fixture("ipc_deck_notification_result.json"))
    );
    // the command ran with its arguments and working folder exactly
    match &t.fake.calls()[0] {
        Call::Command(c) => {
            assert_eq!(c.args, ["--prod"]);
            assert_eq!(c.cwd.as_deref(), Some(Path::new("/Users/studio/site")));
        }
        other => panic!("{other:?}"),
    }
    task.abort();
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn the_keyboards_reasons_end_to_end() {
    let t = start(Opts::default());
    let weather = Arc::new(Weather::default());
    actions(&t.h).unwrap().register(weather.clone()).unwrap();
    let cmd = |id: &str, x: u32, program: &str| {
        json!({"id": id, "x": x % 4, "y": x / 4, "kind": "push", "label": id,
               "action": {"type": "command", "params": {"program": program}}})
    };
    call(
        &t,
        "deck.set",
        one_page(json!([
            cmd("sig", 0, "/usr/bin/true"),
            cmd("nf", 1, "/usr/bin/false"),
            cmd("os", 2, "/bin/ls"),
            {"id": "steps", "x": 3, "y": 0, "kind": "push", "label": "Steps",
             "action": {"type": "multi", "params": {"steps": [
                 {"type": "text", "params": {"text": "x"}},
                 {"type": "command", "params": {"program": "/bin/cat"}}]}}},
            {"id": "op", "x": 0, "y": 1, "kind": "push", "label": "Open",
             "action": {"type": "open", "params": {"target": "https://studio.example"}}},
            {"id": "keys", "x": 1, "y": 1, "kind": "push", "label": "Keys",
             "action": {"type": "hotkey", "params": {"keys": ["meta", "q"]}}},
            {"id": "med", "x": 2, "y": 1, "kind": "push", "label": "Media",
             "action": {"type": "media", "params": {"key": "stop"}}},
            {"id": "wx", "x": 3, "y": 1, "kind": "push", "label": "Weather",
             "action": {"type": "weather.refresh", "params": {"city": "Oslo"}}},
            {"id": "wx2", "x": 0, "y": 2, "kind": "push", "label": "Weather 2",
             "action": {"type": "weather.refresh", "params": {"city": "Bergen"}}},
        ])),
    )
    .await
    .unwrap();
    delivered(&t).await;
    ready(&t, 0).await;
    t.fake.script(
        "/usr/bin/true",
        Script {
            end: Ok(ProcessEnd::Signalled(9)),
            output: vec![],
            delay: Duration::ZERO,
        },
    );
    t.fake
        .script("/usr/bin/false", Script::error("program not found"));
    t.fake.script(
        "/bin/ls",
        Script::error("Resource temporarily unavailable (os error 35)"),
    );
    t.fake.script("/bin/cat", Script::exit(1));
    t.fake.fail_open(Some("cannot open https://studio.example"));
    async fn reason(t: &T, id: &str) -> (Option<String>, Value) {
        let press = simdeck::press(&t.sim, id).await.unwrap();
        let a = acks(t, press, 1).await;
        let detail = log(t).await.remove(0)["detail"].clone();
        (a[0].reason.clone(), detail)
    }
    let s = |x: &str| Some(x.to_string());
    assert_eq!(
        reason(&t, "sig").await,
        (s("was stopped"), json!("stopped by signal 9"))
    );
    assert_eq!(
        reason(&t, "nf").await,
        (s("program not found"), json!("program not found"))
    );
    assert_eq!(
        reason(&t, "os").await,
        (
            s("Resource temporarily unavailable (os error 35)"),
            json!("Resource temporarily unavailable (os error 35)")
        ),
        "an OS message as it is"
    );
    assert_eq!(
        reason(&t, "steps").await,
        (s("program error"), json!("step 2: exit code 1")),
        "the step's own reason, without its number"
    );
    assert_eq!(
        reason(&t, "op").await,
        (
            s("cannot open https://studio.example"),
            json!("cannot open https://studio.example")
        )
    );
    t.fake.fail_keys(Some("needs Accessibility permission"));
    assert_eq!(
        reason(&t, "keys").await,
        (
            s("needs permission"),
            json!("needs Accessibility permission")
        )
    );
    t.fake.fail_keys(Some("not supported on this computer"));
    assert_eq!(
        reason(&t, "med").await,
        (
            s("not supported here"),
            json!("not supported on this computer")
        )
    );
    assert_eq!(t.fake.calls().pop().unwrap(), Call::Media(MediaKey::Stop));
    // a plugin type's detail as it is: 60 bytes cut to 48 (deck_ack_reason_cut's payload)
    *weather.fail.lock().unwrap() = Some("é".repeat(30));
    let (r, detail) = reason(&t, "wx").await;
    assert_eq!(detail, json!("é".repeat(30)));
    let vector = fixture("vectors.json")
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "deck_ack_reason_cut")
        .unwrap()["payload_hex"]
        .as_str()
        .unwrap()
        .to_owned();
    let want = <Ack as m80_proto::msg::Message>::decode(&from_hex(&vector).unwrap()).unwrap();
    assert_eq!(r, want.reason);
    // replaced against the toast's glyph set (latin1)
    *weather.fail.lock().unwrap() = Some("rain — 3 h".into());
    assert_eq!(reason(&t, "wx2").await.0, s("rain ? 3 h"));
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn input_before_an_active_naming_this_computer_is_ignored() {
    let t = start(Opts {
        no_host_id: true,
        story: true,
        ..Opts::default()
    });
    t.linked(1).await;
    sleep(secs(2)).await;
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    sleep(secs(5)).await;
    assert!(simdeck::acks_of(&t.sim, press).is_empty());
    assert!(t.fake.calls().is_empty());
    assert!(log(&t).await.is_empty());
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn toggles_flip_on_success_only_and_come_back_after_a_restart_after_active() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    let n = ready(&t, 0).await;
    // after the ACTIVE the live state is sent: lights on
    t.sim_until("lights on sent", |s| {
        s.ext_ref::<simdeck::DeckState>().is_some_and(|d| {
            d.state_sets
                .iter()
                .any(|r| r.msg.button == "lights" && r.msg.on == Some(Some(true)))
        })
    })
    .await;
    assert!(simdeck::state_sets(&t.sim)
        .iter()
        .all(|r| r.actives_sent >= 1));
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(256);
    let task = t.feature().subscribe(&t.h, "deck", tx).unwrap();
    // a successful run flips it, STATE_SET before the ACK
    let press = simdeck::press(&t.sim, "lights").await.unwrap();
    acks(&t, press, 1).await;
    let last_set = simdeck::state_sets(&t.sim).last().unwrap().clone();
    assert_eq!(
        last_set.msg,
        StateSet {
            button: "lights".into(),
            on: Some(Some(false)),
            ..StateSet::default()
        }
    );
    let ack_seq = t.sim.with(|s| {
        s.ext_ref::<simdeck::DeckState>()
            .unwrap()
            .acks
            .last()
            .unwrap()
            .seq
    });
    assert!(
        last_set.seq < ack_seq,
        "STATE_SET before the ACK: {:?}",
        simdeck::received(&t.sim)
    );
    assert_eq!(
        button(&get(&t).await, "lights")["state"],
        json!({"on": false})
    );
    assert_eq!(
        note(&mut rx, "state").await,
        fixture("ipc_deck_notification_state.json")
    );
    task.abort();
    // a failed run changes nothing
    t.fake.script("/usr/local/bin/hue", Script::exit(1));
    let sets = simdeck::state_sets(&t.sim).len();
    let press = simdeck::press(&t.sim, "lights").await.unwrap();
    assert!(!acks(&t, press, 1).await[0].ok);
    assert_eq!(simdeck::state_sets(&t.sim).len(), sets);
    assert_eq!(
        button(&get(&t).await, "lights")["state"],
        json!({"on": false})
    );
    // on again, then a service restart: sent after the new handshake's ACTIVE, not before
    t.fake.script("/usr/local/bin/hue", Script::exit(0));
    let press = simdeck::press(&t.sim, "lights").await.unwrap();
    acks(&t, press, 1).await;
    let before = simdeck::state_sets(&t.sim).len();
    let t = t.restart().await;
    ready(&t, n).await;
    t.sim_until("lights on again", |s| {
        s.ext_ref::<simdeck::DeckState>()
            .is_some_and(|d| d.state_sets.len() > before)
    })
    .await;
    let again = simdeck::state_sets(&t.sim)[before..].to_vec();
    assert_eq!(
        again[0].msg,
        StateSet {
            button: "lights".into(),
            on: Some(Some(true)),
            ..StateSet::default()
        }
    );
    assert!(
        again.iter().all(|r| r.actives_sent > n),
        "sent after this session's ACTIVE ({n} before): {again:?}"
    );
    t.stop().await;
}

/// The keyboard sends the handshake's ACTIVE right after HELLO and the session forwards EVTs from
/// its start, but m80-link publishes the session ("linked") only once HELLO and INFO are both
/// answered. Here the simulator answers INFO 600 ms late, so the ACTIVE of the restart's handshake
/// (the cached profile, naming this computer, a tick after HELLO) and a tap made right after it both
/// reach the service before the session is published. Both still count for that session (README
/// "Toggles and live state" (b), "Running a press"): the live state is sent after that ACTIVE, and
/// the tap runs and is acknowledged.
#[tokio::test(start_paused = true)]
async fn an_active_and_a_press_before_the_link_is_published_count_for_their_session() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    // the first session syncs: the card then holds this computer's profile (lights on)
    let n = ready(&t, 0).await;
    t.sim_until("lights on sent", |s| {
        s.ext_ref::<simdeck::DeckState>().is_some_and(|d| {
            d.state_sets
                .iter()
                .any(|r| r.msg.button == "lights" && r.msg.on == Some(Some(true)))
        })
    })
    .await;
    t.sim.set_faults(Faults {
        slow_requests: vec![(
            control::ID,
            control::method::INFO,
            Duration::from_millis(600),
        )],
        ..Faults::default()
    });
    let before = simdeck::state_sets(&t.sim).len();
    let t = t.restart().await;
    let n2 = ready(&t, n).await;
    assert_eq!(
        simprofile::sent(&t.sim).last().unwrap().source,
        m80_proto::chan::profile::Source::Cache,
        "the handshake's activation"
    );
    assert!(
        t.h.link().state().linked().is_none(),
        "the ACTIVE came before INFO's answer: {:?}",
        t.h.link().state()
    );
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    assert!(
        t.h.link().state().linked().is_none(),
        "the tap came before INFO's answer too"
    );
    t.linked(1).await;
    timeout(
        secs(10),
        t.sim_until("lights on again", |s| {
            s.ext_ref::<simdeck::DeckState>()
                .is_some_and(|d| d.state_sets.len() > before)
        }),
    )
    .await
    .expect("the live state is sent after the handshake's ACTIVE");
    let again = simdeck::state_sets(&t.sim)[before..].to_vec();
    assert_eq!(
        again[0].msg,
        StateSet {
            button: "lights".into(),
            on: Some(Some(true)),
            ..StateSet::default()
        }
    );
    assert!(again.iter().all(|r| r.actives_sent >= n2), "{again:?}");
    // the profile feature keeps that ACTIVE for the session too
    let p = call(&t, "profile.get", json!({})).await.unwrap();
    assert_eq!(
        (
            p["active_on_device"]["host_id"].clone(),
            p["active_on_device"]["source"].clone()
        ),
        (json!(STUDIO), json!("cache")),
        "{p}"
    );
    let a = timeout(secs(10), acks(&t, press, 1))
        .await
        .expect("the tap made after the ACTIVE is acknowledged");
    assert_eq!(a, [ack_fixture("ack_ok.json", press)]);
    assert_eq!(
        t.fake
            .calls()
            .iter()
            .filter_map(Call::argv)
            .collect::<Vec<_>>(),
        [["/usr/bin/open", "-a", "Terminal"]],
        "the tap ran once"
    );
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn deck_set_dropping_a_toggle_drops_its_state() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let mut p = set_params(&get(&t).await["pages"]);
    button_mut(&mut p["pages"], "lights")["kind"] = json!("push");
    let r = call(&t, "deck.set", p).await.unwrap();
    assert_eq!(button(&r, "lights")["state"], Value::Null);
    let state: Value =
        serde_json::from_slice(&std::fs::read(t.deck_dir().join("state.json")).unwrap()).unwrap();
    assert_eq!(state["buttons"], json!({}));
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_page_action_sends_page_and_channel_5_has_no_requests() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    let press = simdeck::press(&t.sim, "main").await.unwrap();
    assert!(acks(&t, press, 1).await[0].ok);
    assert_eq!(simdeck::host_pages(&t.sim), ["main"]);
    // a PAGE from the keyboard is taken (and changes nothing here)
    simdeck::page(&t.sim, "media").await.unwrap();
    // channel 5 has no device requests (ERR 1 "unknown method"), and the simulator answers a host
    // REQ of the retired method 1 the same way (deck_layout_set_retired_err)
    let e = t.sim.request_raw(5, 3, vec![]).await.unwrap_err();
    assert!(
        matches!(&e, LinkError::Remote { code: ErrorCode::UnknownMethod, msg } if msg == "unknown method"),
        "{e:?}"
    );
    let e = t.h.link().request_raw(5, 1, vec![]).await.unwrap_err();
    assert!(
        matches!(&e, LinkError::Remote { code: ErrorCode::UnknownMethod, msg } if msg == "unknown method"),
        "{e:?}"
    );
    t.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_plugin_type_runs_sees_its_inputs_sets_state_for_its_own_buttons_and_unregisters() {
    let t = start(Opts::default());
    let weather = Arc::new(Weather::default());
    let reg = actions(&t.h).unwrap();
    reg.register(weather.clone()).unwrap();
    call(
        &t,
        "deck.set",
        one_page(json!([
            {"id": "wx", "x": 0, "y": 0, "kind": "toggle", "label": "Weather",
             "action": {"type": "weather.refresh", "params": {"city": "Oslo"}}},
            {"id": "term", "x": 1, "y": 0, "kind": "push", "label": "Terminal",
             "action": {"type": "command", "params": {"program": "/usr/bin/true"}}}
        ])),
    )
    .await
    .unwrap();
    delivered(&t).await;
    ready(&t, 0).await;
    let press = simdeck::press(&t.sim, "wx").await.unwrap();
    assert!(acks(&t, press, 1).await[0].ok);
    assert_eq!(
        *weather.runs.lock().unwrap(),
        [RunCtx {
            button: Some("wx".into()),
            source: RunSource::Press
        }]
    );
    assert_eq!(
        *weather.inputs.lock().unwrap(),
        [
            ("wx".to_string(), InputEv::Down),
            ("wx".to_string(), InputEv::Up)
        ]
    );
    assert!(
        simdeck::state_sets(&t.sim).is_empty(),
        "a reported toggle is not flipped by its run"
    );
    // set_state: its own buttons only; label and badge replaced against the glyph set
    reg.set_state(
        "weather",
        "wx",
        StatePatch {
            on: Some(Some(true)),
            label: Some(Some("Oslo 4°C — rain".into())),
            badge: Some(Some("é!".into())),
            progress: Some(Some(140)),
            ..StatePatch::default()
        },
    );
    reg.set_state(
        "weather",
        "term",
        StatePatch {
            badge: Some(Some("3".into())),
            ..StatePatch::default()
        },
    );
    reg.set_state(
        "clock",
        "wx",
        StatePatch {
            badge: Some(Some("9".into())),
            ..StatePatch::default()
        },
    );
    t.sim_until("STATE_SET", |s| {
        s.ext_ref::<simdeck::DeckState>()
            .is_some_and(|d| !d.state_sets.is_empty())
    })
    .await;
    sleep(secs(1)).await;
    let sets = simdeck::state_sets(&t.sim);
    assert_eq!(sets.len(), 1, "{sets:?}");
    assert_eq!(
        sets[0].msg,
        StateSet {
            button: "wx".into(),
            on: Some(Some(true)),
            label: Some(Some("Oslo 4°C — rain".into())),
            badge: Some(Some("?!".into())),
            progress: Some(Some(100)),
            ..StateSet::default()
        }
    );
    let wx = get(&t).await;
    assert_eq!(
        button(&wx, "wx")["state"],
        json!({"on": true, "label": "Oslo 4°C — rain", "badge": "é!", "progress": 100}),
        "deck.get keeps the plugin's text"
    );
    assert_eq!(button(&wx, "term")["state"], Value::Null);
    // reset one member
    reg.set_state(
        "weather",
        "wx",
        StatePatch {
            badge: Some(None),
            ..StatePatch::default()
        },
    );
    t.sim_until("reset", |s| {
        s.ext_ref::<simdeck::DeckState>()
            .is_some_and(|d| d.state_sets.len() == 2)
    })
    .await;
    assert_eq!(simdeck::state_sets(&t.sim)[1].msg.badge, Some(None));
    // no INPUT reaches the type while the computer is locked (its press is refused)
    t.fake.set_locked(true);
    let inputs = weather.inputs.lock().unwrap().len();
    let press = simdeck::press(&t.sim, "wx").await.unwrap();
    assert_eq!(
        acks(&t, press, 1).await[0].reason.as_deref(),
        Some("computer locked")
    );
    assert_eq!(weather.inputs.lock().unwrap().len(), inputs);
    t.fake.set_locked(false);
    // a type that panics ends its run as failed; the button is not left running
    *weather.panic.lock().unwrap() = true;
    let press = simdeck::press(&t.sim, "wx").await.unwrap();
    let a = acks(&t, press, 1).await;
    assert!(!a[0].ok);
    assert!(
        a[0].reason
            .as_deref()
            .unwrap()
            .starts_with("the action stopped"),
        "{a:?}"
    );
    *weather.panic.lock().unwrap() = false;
    let press = simdeck::press(&t.sim, "wx").await.unwrap();
    assert!(acks(&t, press, 1).await[0].ok, "runs again");
    // unregistered: its presses are refused "not available"
    reg.unregister_plugin("weather");
    let press = simdeck::press(&t.sim, "wx").await.unwrap();
    assert_eq!(
        acks(&t, press, 1).await[0].reason.as_deref(),
        Some("not available")
    );
    assert_eq!(weather.runs.lock().unwrap().len(), 3);
    t.stop().await;
}

/// The run log of the fixtures' story: a test, a refusal, a long press, a toggle, a failed deploy.
#[tokio::test(start_paused = true)]
async fn the_log_of_the_story_is_ipc_deck_log_and_each_run_is_an_activity_entry() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    let term = button(&get(&t).await, "term")["action"].clone();
    call(&t, "deck.test", json!({"action": term, "button": "term"}))
        .await
        .unwrap();
    t.fake.set_locked(true);
    let p = simdeck::press(&t.sim, "term").await.unwrap();
    acks(&t, p, 1).await;
    t.fake.set_locked(false);
    let p = simdeck::long_press(&t.sim, "mute").await.unwrap();
    acks(&t, p, 1).await;
    let p = simdeck::press(&t.sim, "lights").await.unwrap();
    acks(&t, p, 1).await;
    t.fake.script(
        "/Users/studio/bin/deploy.sh",
        Script::exit(1).after(Duration::from_millis(2310)),
    );
    let p = simdeck::press(&t.sim, "deploy").await.unwrap();
    acks(&t, p, 2).await;
    let fx = fixture("ipc_deck_log.json");
    let r = call(&t, "deck.log", fx["params"].clone()).await.unwrap();
    assert_eq!(loose(r), loose(fx["result"].clone()));
    // the activity history: one deck_run per run, label, outcome, button and ms only
    let recent = activity(&t.h).unwrap().recent(10);
    let runs: Vec<(String, String, Value)> = recent
        .iter()
        .filter(|e| e.kind == "deck_run")
        .map(|e| {
            (
                e.title.clone(),
                e.detail.clone(),
                e.data.clone().unwrap()["button"].clone(),
            )
        })
        .collect();
    assert_eq!(
        runs,
        [
            ("Deploy".to_string(), "failed".to_string(), json!("deploy")),
            ("Lights".into(), "ok".into(), json!("lights")),
            ("Mute".into(), "ok".into(), json!("mute")),
            ("Terminal".into(), "refused".into(), json!("term")),
            ("Terminal".into(), "ok".into(), json!("term")),
        ]
    );
    for e in recent.iter().filter(|e| e.kind == "deck_run") {
        let data = e.data.clone().unwrap();
        assert_eq!(
            data.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["button", "ms"],
            "never the parameters, the output or typed text"
        );
    }
    t.stop().await;
}

fn cbor_keys(v: &Cbor, out: &mut std::collections::BTreeSet<String>) {
    match v {
        Cbor::Map(m) => {
            for (k, x) in m {
                out.insert(k.as_text().unwrap_or("?").to_owned());
                cbor_keys(x, out);
            }
        }
        Cbor::Array(a) => a.iter().for_each(|x| cbor_keys(x, out)),
        _ => {}
    }
}

/// Safety rule 1: the keyboard never holds what a button does. The section carries ids, labels,
/// icons and colours only.
#[tokio::test(start_paused = true)]
async fn the_keyboard_never_gets_what_a_button_does() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let mut keys = std::collections::BTreeSet::new();
    cbor_keys(&simdeck::layout_value(&t.sim).unwrap(), &mut keys);
    let allowed = [
        "v", "pages", "id", "cols", "rows", "buttons", "x", "y", "w", "h", "kind", "label", "icon",
        "fill", "hue", "bg", "fg", "target",
    ];
    assert!(
        keys.iter().all(|k| allowed.contains(&k.as_str())),
        "{keys:?}"
    );
    let text = String::from_utf8_lossy(&simdeck::layout(&t.sim).unwrap()).into_owned();
    for secret in [
        "/usr/bin/open",
        "deploy.sh",
        "--prod",
        "/Users/studio/site",
        "studio.example",
        "Best,",
        "/usr/local/bin/hue",
        "Media",
    ] {
        assert!(!text.contains(secret), "the section carries {secret:?}");
    }
    t.stop().await;
}

/// Safety rules 2 and 6: nothing received from the keyboard chooses what runs. An INPUT names a page
/// and a button; the stored configuration's action runs, whatever page or layout the keyboard
/// claims, and a malformed INPUT is dropped.
#[tokio::test(start_paused = true)]
async fn the_stored_configuration_decides_what_runs_not_the_keyboard() {
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    ready(&t, 0).await;
    let press = simdeck::next_press(&t.sim);
    simdeck::input(
        &t.sim,
        Input {
            page: "media".into(),
            button: "term".into(),
            ev: InputEvent::Up,
            t_ms: 1,
            press,
        },
    )
    .await
    .unwrap();
    acks(&t, press, 1).await;
    assert_eq!(
        t.fake.calls()[0].argv().unwrap(),
        ["/usr/bin/open", "-a", "Terminal"]
    );
    // an edit takes effect at once, whatever layout the keyboard still shows
    let mut p = set_params(&get(&t).await["pages"]);
    button_mut(&mut p["pages"], "term")["action"] =
        json!({"type": "text", "params": {"text": "edited"}});
    call(&t, "deck.set", p).await.unwrap();
    t.fake.clear();
    let press = simdeck::press(&t.sim, "term").await.unwrap();
    acks(&t, press, 1).await;
    assert_eq!(t.fake.calls(), [Call::Text("edited".into())]);
    // malformed INPUT is dropped: an unknown ev, a bad id, a missing key
    t.fake.clear();
    let n = simdeck::acks(&t.sim).len();
    let input = |ev: &str, button: &str| {
        Cbor::Map(vec![
            (Cbor::text("page"), Cbor::text("main")),
            (Cbor::text("button"), Cbor::text(button)),
            (Cbor::text("ev"), Cbor::text(ev)),
            (Cbor::text("t_ms"), Cbor::Integer(1)),
            (Cbor::text("press"), Cbor::Integer(990)),
        ])
        .to_canonical()
    };
    simdeck::raw(&t.sim, 3, input("tap", "term")).await.unwrap();
    simdeck::raw(&t.sim, 3, input("up", "te rm")).await.unwrap();
    simdeck::raw(&t.sim, 3, vec![0xa0]).await.unwrap();
    sleep(secs(3)).await;
    assert_eq!(simdeck::acks(&t.sim).len(), n);
    assert!(t.fake.calls().is_empty());
    t.stop().await;
}

/// The plugin action registry (`docs/contracts/deck/README.md` "Seams"), as the plugin runtime will
/// reach it: through the service handle. Holds for the stub and for deck-host's implementation.
#[tokio::test]
async fn deck_actions_seam_is_reachable_through_the_handle() {
    struct Show;
    impl ActionType for Show {
        fn info(&self) -> ActionTypeInfo {
            ActionTypeInfo {
                id: "weather.show".into(),
                name: "Show the weather".into(),
                plugin: "weather".into(),
                params: json!({"type": "object", "properties": {}}),
                state: StateSource::Press,
            }
        }
        fn validate(&self, _params: &Value) -> Result<(), ParamError> {
            Ok(())
        }
        fn run<'a>(
            &'a self,
            _h: &'a ServiceHandle,
            _ctx: RunCtx,
            _params: &'a Value,
        ) -> BoxFuture<'a, RunOutcome> {
            Box::pin(async { RunOutcome::Ok })
        }
    }

    let t = common::start(|_| {}, |_| {});
    let a = actions(&t.h).expect("the deck feature is registered");
    assert!(
        Arc::ptr_eq(&a, &actions(&t.h).unwrap()),
        "one registry per service"
    );
    a.register(Arc::new(Show)).unwrap();
    assert!(a.register(Arc::new(Show)).is_err(), "one type per id");
    assert_eq!(a.ids(), ["weather.show"]);
    a.unregister_plugin("weather");
    assert!(a.ids().is_empty());
    t.shutdown().await;
}

/// The in-process harness (no config directory): the configuration is in memory and the files in a
/// temporary directory; `deck.get` answers the default configuration.
#[tokio::test]
async fn without_a_config_directory_the_default_configuration_is_served() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let v = m80d::ipc::dispatch(&t.h, "deck.get", None).await.unwrap();
    assert_eq!(
        v["pages"],
        json!([{"id": "main", "name": "Main", "cols": 4, "rows": 4, "buttons": []}])
    );
    assert_eq!(v["rev"], 0);
    let p = t.h.feature::<ProfileFeature>().unwrap().get();
    let deck = p.sections.iter().find(|s| s.name == "deck").unwrap();
    assert_eq!(
        (deck.bytes, deck.sha256.clone()),
        (None, None),
        "no button: no section"
    );
    let dir =
        t.h.feature::<m80d::features::deck::DeckFeature>()
            .unwrap()
            .store_dir()
            .unwrap();
    assert_eq!(
        dir,
        t.private.data_dir().join("deck"),
        "the harness's private place"
    );
    t.shutdown().await;
}

/// An unreadable `config.json` at start: the default configuration, the file kept as
/// `config.json.bad`.
#[tokio::test]
async fn an_unreadable_config_json_gives_the_default_and_is_kept_as_bad() {
    let (sim, sd) = new_sim(&Opts::default());
    let cfg = tempfile::tempdir().unwrap();
    std::fs::write(
        cfg.path().join("config.toml"),
        config_text(&Opts::default()),
    )
    .unwrap();
    std::fs::create_dir_all(cfg.path().join("deck")).unwrap();
    std::fs::write(cfg.path().join("deck/config.json"), b"{\"v\": 1, \"rev\": ").unwrap();
    let fake = FakeExecutor::new();
    let render = FakeRenderer::new();
    let t = T {
        t: launch(&sim, cfg.path(), &fake, &render, &Opts::default()),
        fake,
        render,
        cfg,
        _sim_sd: sd,
    };
    let v = get(&t).await;
    assert_eq!(v["rev"], 0);
    assert_eq!(v["pages"][0]["id"], "main");
    assert!(t.deck_dir().join("config.json.bad").is_file());
    t.stop().await;
}

/// `-32004` when the configuration cannot be written; nothing changes. (The test makes its own
/// temporary directory read-only, then gives the permission back.)
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn deck_set_reports_a_write_failure_and_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let t = start(Opts {
        story: true,
        ..Opts::default()
    });
    delivered(&t).await;
    let before = get(&t).await;
    let mut p = set_params(&before["pages"]);
    button_mut(&mut p["pages"], "mute")["label"] = json!("Quiet");
    let dir = t.deck_dir();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = call(&t, "deck.set", p).await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let e = r.unwrap_err();
    assert_eq!(e.code, -32004, "{e:?}");
    assert_eq!(get(&t).await, before);
    assert_eq!(t.changed(), 0);
    t.stop().await;
}

/// The default configuration exports no part; an archive without a deck part gives the default
/// configuration back (live state cleared).
#[tokio::test(start_paused = true)]
async fn the_default_configuration_has_no_part_and_an_archive_without_one_resets() {
    let t = start(Opts::default());
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("empty.m80profile");
    call(&t, "profile.export", json!({"path": out.to_str().unwrap()}))
        .await
        .unwrap();
    let a: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert!(a["parts"].get("deck").is_none(), "{}", a["parts"]);
    call(
        &t,
        "deck.set",
        one_page(json!([{"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"}])),
    )
    .await
    .unwrap();
    import(&t, &out).await.unwrap();
    let v = get(&t).await;
    assert_eq!(v["rev"], 2);
    assert_eq!(
        v["pages"],
        json!([{"id": "main", "name": "Main", "cols": 4, "rows": 4, "buttons": []}])
    );
    t.stop().await;
}
