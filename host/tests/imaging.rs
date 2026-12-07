//! imaging: the m80d feature (service-lane acceptance tests of `docs/contracts/imaging/README.md` and
//! `ipc.md`), against m80-sim, with the contract's IPC fixtures. Pictures are made here (PNG written byte
//! by byte with stored deflate; the JPEGs of `crates/m80-image/tests/data/`). Picture ids and every
//! `sha256` depend on the pipeline's output, so fixtures are compared with those values normalised
//! (README "Acceptance tests": "compared for shape only"); everything else is compared exactly.
//!
//! Every service here starts with an `[imaging]` table in its config: the real defaults (the shared
//! harness gives other features' tests an explicitly empty slot instead).

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::Connector;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::imaging::{wallpapers, ImagingFeature, ImagingStoreDir, WallpaperKeys};
use m80d::features::profile::{self, SectionAsset};
use m80d::features::theme::{section, ThemeFeature, ThemeStoreDir};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::time::timeout;

const STARTERS: [(&str, &str); 6] = [
    ("contour", "Contour"),
    ("phase", "Phase"),
    ("orbit", "Orbit"),
    ("tide", "Tide"),
    ("fold", "Fold"),
    ("lanes", "Lanes"),
];
const WALLPAPER_BYTES: u64 = 460_812;
/// The fixtures' example picture ids (`fixtures/README.md`).
const FIX_LAKE: &str = "c3530fdc473fe032";
/// Real defaults: never-written slots.
const DEFAULTS: &str = "[imaging]\n";

// ---- the service ------------------------------------------------------------------------------

struct T {
    t: Harness,
    cfg_dir: TempDir,
    walls: TempDir,
    themes: TempDir,
    /// Source pictures (outside the service's locations, as a person's files are).
    pics: TempDir,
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

fn fixture(rel: &str) -> Value {
    let p = root().join(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn fix(name: &str) -> Value {
    fixture(&format!("docs/contracts/imaging/fixtures/{name}"))
}

fn start(config: &str) -> T {
    let cfg_dir = tempfile::tempdir().unwrap();
    std::fs::write(cfg_dir.path().join("config.toml"), config).unwrap();
    start_in(
        cfg_dir,
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    )
}

fn start_in(cfg_dir: TempDir, walls: TempDir, themes: TempDir, pics: TempDir) -> T {
    let sd = tempfile::tempdir().unwrap();
    let plugins = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let path = cfg_dir.path().join("config.toml");
    let mut config = Config::load(&path).unwrap();
    config.plugins.store_dir = plugins.path().display().to_string();
    let mut extensions = Extensions::default();
    extensions.insert(ThemeStoreDir(themes.path().to_path_buf()));
    extensions.insert(ImagingStoreDir(walls.path().to_path_buf()));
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
        walls,
        themes,
        pics,
    }
}

/// Stops the service and starts a new one on the same config file and stores.
async fn restart(t: T) -> T {
    let T {
        t,
        cfg_dir,
        walls,
        themes,
        pics,
    } = t;
    t.shutdown().await;
    start_in(cfg_dir, walls, themes, pics)
}

async fn call(t: &T, method: &str, params: Value) -> Result<Value, ErrorObject> {
    timeout(
        Duration::from_secs(120),
        m80d::ipc::dispatch(&t.h, method, Some(params)),
    )
    .await
    .expect("the call returns")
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

fn feature(t: &T) -> &ImagingFeature {
    t.h.feature::<ImagingFeature>().unwrap()
}

fn theme(t: &T) -> &ThemeFeature {
    t.h.feature::<ThemeFeature>().unwrap()
}

fn changed(t: &T) -> u64 {
    profile::sections(&t.h).unwrap().changed_count("theme")
}

fn config_text(t: &T) -> String {
    std::fs::read_to_string(t.cfg_dir.path().join("config.toml")).unwrap_or_default()
}

fn store_files(t: &T) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(t.walls.path())
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn no_note(rx: &mut broadcast::Receiver<m80_ipc::api::imaging::Wallpapers>) {
    assert!(
        matches!(rx.try_recv(), Err(broadcast::error::TryRecvError::Empty)),
        "no notification"
    );
}

async fn note(rx: &mut broadcast::Receiver<m80_ipc::api::imaging::Wallpapers>) -> Value {
    let n = timeout(Duration::from_secs(30), rx.recv())
        .await
        .expect("a notification")
        .unwrap();
    serde_json::to_value(n).unwrap()
}

// ---- pictures made here ------------------------------------------------------------------------

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (n, e) in t.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *e = c;
    }
    t
}

fn crc32(t: &[u32; 256], parts: &[&[u8]]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for p in parts {
        for &b in *p {
            c = t[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
    }
    !c
}

/// A PNG (8-bit, colour type `ct`: 0 grey, 2 RGB) with stored deflate, from its raw samples.
fn png(w: u32, h: u32, ct: u8, samples: &[u8]) -> Vec<u8> {
    let bpp = if ct == 2 { 3 } else { 1 };
    let line = w as usize * bpp;
    let mut raw = Vec::with_capacity((line + 1) * h as usize);
    for row in samples.chunks(line) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in raw.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, c) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let n = c.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let t = crc_table();
    let chunk = |kind: &[u8; 4], data: &[u8]| {
        let mut c = (data.len() as u32).to_be_bytes().to_vec();
        c.extend_from_slice(kind);
        c.extend_from_slice(data);
        c.extend_from_slice(&crc32(&t, &[kind, data]).to_be_bytes());
        c
    };
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, ct, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    out.extend(chunk(b"IHDR", &ihdr));
    out.extend(chunk(b"IDAT", &z));
    out.extend(chunk(b"IEND", &[]));
    out
}

fn rgb(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let s: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .flat_map(|(x, y)| f(x, y))
        .collect();
    png(w, h, 2, &s)
}

fn noise(seed: u32) -> impl Fn(u32, u32) -> u32 {
    move |x, y| {
        let mut v = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ seed)
            .wrapping_mul(2_654_435_761);
        v ^= v >> 15;
        v.wrapping_mul(2_246_822_519)
    }
}

/// Writes a picture into the test's own folder and returns its path.
fn picture(t: &T, name: &str, bytes: &[u8]) -> String {
    let p = t.pics.path().join(name);
    std::fs::write(&p, bytes).unwrap();
    p.display().to_string()
}

fn lake(t: &T) -> String {
    picture(
        t,
        "Lake at dusk.png",
        &rgb(64, 48, |x, y| [40 + x as u8, 60 + y as u8, 120]),
    )
}

fn field(t: &T) -> String {
    picture(
        t,
        "Field.png",
        &rgb(400, 300, |x, y| {
            [96 + (x / 8) as u8, 122, 74 + (y / 8) as u8]
        }),
    )
}

fn jpeg_data(name: &str) -> Vec<u8> {
    std::fs::read(root().join("host/crates/m80-image/tests/data").join(name)).unwrap()
}

// ---- comparing with the fixtures ---------------------------------------------------------------

/// `v` with every `sha256` value replaced by a marker (after checking it is 64 hex digits) and every
/// picture id in `ids` replaced by the fixture's id it stands for.
fn normal(v: &Value, ids: &[(&str, &str)]) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| {
                    let x = match (k.as_str(), x) {
                        ("sha256", Value::String(s)) => {
                            assert!(
                                s.len() == 64
                                    && s.bytes()
                                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                                "sha256 {s:?}"
                            );
                            json!("<sha256>")
                        }
                        ("id", Value::String(s)) => json!(ids
                            .iter()
                            .find(|(a, _)| a == s)
                            .map_or(s.as_str(), |(_, b)| b)),
                        _ => normal(x, ids),
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(|x| normal(x, ids)).collect()),
        Value::String(s) => json!(ids
            .iter()
            .find(|(a, _)| a == s)
            .map_or(s.as_str(), |(_, b)| b)),
        other => other.clone(),
    }
}

fn assert_shape(got: &Value, want: &Value, ids: &[(&str, &str)], what: &str) {
    assert_eq!(normal(got, ids), normal(want, &[]), "{what}");
}

fn assert_error(e: &ErrorObject, want: &Value, what: &str) {
    assert_eq!(e.code, want["code"].as_i64().unwrap(), "{what}: {e:?}");
    assert_eq!(e.data.as_ref().unwrap(), &want["data"], "{what}: {e:?}");
}

/// The fixture story's base: global active, `[contour, lake]`, hourly (`ipc_imaging_get.json`).
async fn story() -> (T, String) {
    let t = start(DEFAULTS);
    let r = ok(&t, "imaging.add", json!({"path": lake(&t)})).await;
    let id = r["id"].as_str().unwrap().to_owned();
    ok(&t, "imaging.set", json!({"rotate_s": 3600})).await;
    (t, id)
}

// ---- tests -------------------------------------------------------------------------------------

/// Starters: all six process at start, their files are in the store, `imaging.get` lists them in the
/// `wallpapers.json` order with its names; a fresh install shows the theme's starter (I6).
#[tokio::test]
async fn starters_are_processed_at_start_and_listed() {
    let t = start(DEFAULTS);
    let g = ok(&t, "imaging.get", json!({})).await;
    let ids: Vec<&str> = g["starters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, STARTERS.map(|s| s.0));
    for (w, (id, name)) in g["starters"].as_array().unwrap().iter().zip(STARTERS) {
        assert_eq!(
            (w["name"].as_str(), w["starter"].as_bool()),
            (Some(name), Some(true))
        );
        let file = t.walls.path().join(format!("starter-{id}.m80i"));
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(bytes.len() as u64, WALLPAPER_BYTES, "{id}");
        assert_eq!(
            &bytes[..12],
            b"M80I\xe0\x01\xe0\x01\x00\x00\x00\x00",
            "{id}: 480 x 480 fmt 0"
        );
        assert_eq!(
            w["sha256"].as_str().unwrap(),
            hex(&Sha256::digest(&bytes)),
            "{id}"
        );
    }
    // graphite names contour: a never-written slot shows it
    assert_eq!(g["wallpapers"].as_array().unwrap().len(), 1);
    assert_eq!(g["wallpapers"][0]["id"], "contour");
    assert_eq!(
        (g["default"].as_bool(), g["rotate_s"].as_u64()),
        (Some(true), Some(0))
    );
    assert_eq!(
        (g["scope"].as_str(), g["slot"].as_str()),
        (Some("global"), Some("global"))
    );
    // nothing written by reading
    assert!(!config_text(&t).contains("imaging."), "{}", config_text(&t));
    // the theme section carries it: wp = [contour], its file as the asset
    let c = theme(&t).section_provider().build().unwrap().unwrap();
    let contour = hex_bytes(g["wallpapers"][0]["sha256"].as_str().unwrap());
    assert_eq!(c.assets.len(), 1);
    assert_eq!(c.assets[0].sha256, contour);
    // a restart rewrites nothing (same bytes) and lists the same
    let before = std::fs::metadata(t.walls.path().join("starter-contour.m80i"))
        .unwrap()
        .modified()
        .unwrap();
    let t = restart(t).await;
    assert_eq!(ok(&t, "imaging.get", json!({})).await, g);
    let after = std::fs::metadata(t.walls.path().join("starter-contour.m80i"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after, "an unchanged starter file is not rewritten");
    t.t.shutdown().await;
}

fn hex_bytes(s: &str) -> [u8; 32] {
    let v: Vec<u8> = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    v.try_into().unwrap()
}

/// Every `ipc_imaging_*.json` call against a service holding that story.
#[tokio::test]
async fn the_contract_story_call_by_call() {
    let (t, lake_id) = story().await;
    let ids = [(lake_id.as_str(), FIX_LAKE)];
    let f = fix("ipc_imaging_get.json");
    assert_shape(
        &ok(&t, "imaging.get", json!({})).await,
        &f["result"],
        &ids,
        "get",
    );
    assert_eq!(
        &lake_id[..],
        &ok(&t, "imaging.get", json!({})).await["wallpapers"][1]["sha256"]
            .as_str()
            .unwrap()[..16]
    );
    assert!(t.walls.path().join(format!("{lake_id}.m80i")).is_file());

    // add: a cropped picture "Field" (the fixture's 4032 x 3024 JPEG stands as a 400 x 300 PNG)
    let r = ok(
        &t,
        "imaging.add",
        json!({"path": field(&t), "crop": {"x": 50, "y": 0, "size": 300}}),
    )
    .await;
    let field_id = r["id"].as_str().unwrap().to_owned();
    let f = fix("ipc_imaging_add.json");
    let fix_field = f["result"]["id"].as_str().unwrap();
    let ids2 = [(lake_id.as_str(), FIX_LAKE), (field_id.as_str(), fix_field)];
    assert_shape(&r, &f["result"], &ids2, "add");
    // adding it again changes nothing and returns it
    let again = ok(
        &t,
        "imaging.add",
        json!({"path": field(&t), "crop": {"x": 50, "y": 0, "size": 300}}),
    )
    .await;
    assert_eq!(again, r);
    ok(&t, "imaging.remove", json!({"id": field_id})).await;
    assert!(
        !t.walls.path().join(format!("{field_id}.m80i")).exists(),
        "deleted with its last reference"
    );

    // add a starter
    let f = fix("ipc_imaging_add_starter.json");
    assert_shape(
        &ok(&t, "imaging.add", f["params"].clone()).await,
        &f["result"],
        &ids,
        "add starter",
    );
    ok(&t, "imaging.remove", json!({"id": "orbit"})).await;

    // errors of add: unsupported (a TIFF), a crop leaving the picture
    let f = fix("ipc_imaging_add_error_unsupported.json");
    let tiff = picture(&t, "scan.tiff", b"II*\0\x08\0\0\0\0\0");
    let e = err(&t, "imaging.add", json!({"path": tiff})).await;
    assert_error(&e, &f["error"], "unsupported");
    assert_eq!(e.message, f["error"]["message"].as_str().unwrap());
    let f = fix("ipc_imaging_add_error_crop.json");
    let e = err(
        &t,
        "imaging.add",
        json!({"path": field(&t), "crop": {"x": 101, "y": 0, "size": 300}}),
    )
    .await;
    assert_error(&e, &f["error"], "crop");
    assert_eq!(e.message, "the crop square leaves the picture (400 x 300)");

    // set: reorder and rotate every 10 minutes; the notification is the new state
    let mut rx = feature(&t).subscribe_notes();
    let f = fix("ipc_imaging_set.json");
    let params = normal(&f["params"], &[(FIX_LAKE, lake_id.as_str())]);
    assert_shape(
        &ok(&t, "imaging.set", params).await,
        &f["result"],
        &ids,
        "set",
    );
    assert_shape(
        &note(&mut rx).await,
        &fix("ipc_imaging_notification.json"),
        &ids,
        "notification",
    );
    no_note(&mut rx);
    let f = fix("ipc_imaging_set_error_unknown.json");
    let e = err(&t, "imaging.set", f["params"].clone()).await;
    assert_error(&e, &f["error"], "unknown");
    assert_eq!(e.message, f["error"]["message"].as_str().unwrap());
    ok(
        &t,
        "imaging.set",
        json!({"wallpapers": ["contour", lake_id], "rotate_s": 3600}),
    )
    .await;
    let _ = note(&mut rx).await;

    // remove the lake: [contour], its file deleted
    let f = fix("ipc_imaging_remove.json");
    let params = normal(&f["params"], &[(FIX_LAKE, lake_id.as_str())]);
    assert_shape(
        &ok(&t, "imaging.remove", params).await,
        &f["result"],
        &ids,
        "remove",
    );
    assert!(!t.walls.path().join(format!("{lake_id}.m80i")).exists());
    t.t.shutdown().await;

    // this computer's own wallpapers: the scope switch copies the global list, rotation off
    let (t, lake_id) = story().await;
    let ids = [(lake_id.as_str(), FIX_LAKE)];
    let f = fix("ipc_imaging_set_scope.json");
    assert_shape(
        &ok(&t, "imaging.set", f["params"].clone()).await,
        &f["result"],
        &ids,
        "set scope",
    );
    assert_eq!(
        theme(&t).active().scope,
        m80_ipc::api::theme::Scope::ThisComputer
    );
    let tg = ok(&t, "theme.get", json!({})).await;
    assert_eq!(tg["active"]["scope"], "this_computer");
    // the shared slot from the "All computers" view
    let f = fix("ipc_imaging_get_slot.json");
    assert_shape(
        &ok(&t, "imaging.get", f["params"].clone()).await,
        &f["result"],
        &ids,
        "get slot",
    );
    // editing it: the shared list changes, the scope does not, no section change, no notification
    let mut rx = feature(&t).subscribe_notes();
    let (n0, bytes0) = (changed(&t), theme(&t).section_bytes());
    let f = fix("ipc_imaging_set_slot.json");
    assert_shape(
        &ok(&t, "imaging.set", f["params"].clone()).await,
        &f["result"],
        &ids,
        "set slot",
    );
    assert_eq!((changed(&t), theme(&t).section_bytes()), (n0, bytes0));
    no_note(&mut rx);
    let f = fix("ipc_imaging_set_slot_error.json");
    let e = err(&t, "imaging.set", f["params"].clone()).await;
    assert_error(&e, &f["error"], "slot error");
    assert_eq!(e.message, f["error"]["message"].as_str().unwrap());
    t.t.shutdown().await;
}

/// `imaging.inspect` (the fixture's shape: size, format, a 448 px preview) and `imaging.image`.
#[tokio::test]
async fn inspect_and_image() {
    let t = start(DEFAULTS);
    let f = fix("ipc_imaging_inspect.json");
    let p = picture(
        &t,
        "big.png",
        &rgb(1000, 750, |x, y| [(x / 4) as u8, (y / 3) as u8, 74]),
    );
    let r = ok(&t, "imaging.inspect", json!({"path": p})).await;
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&r), keys(&f["result"]));
    assert_eq!(keys(&r["preview"]), keys(&f["result"]["preview"]));
    assert_eq!(
        (r["w"].as_u64(), r["h"].as_u64(), r["format"].as_str()),
        (Some(1000), Some(750), Some("png"))
    );
    assert_eq!(
        (r["preview"]["w"].as_u64(), r["preview"]["h"].as_u64()),
        (Some(448), Some(336))
    );
    let png = b64_decode(r["preview"]["png_base64"].as_str().unwrap());
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[16..24], &[0, 0, 1, 0xC0, 0, 0, 1, 0x50], "448 x 336");
    // a JPEG stored turned: its displayed size; nothing stored by inspecting
    let j = picture(&t, "turned.jpg", &jpeg_data("orient_6.jpg"));
    let r = ok(&t, "imaging.inspect", json!({"path": j})).await;
    assert_eq!(
        (r["w"].as_u64(), r["h"].as_u64(), r["format"].as_str()),
        (Some(2), Some(3), Some("jpeg"))
    );
    assert_eq!(
        (r["preview"]["w"].as_u64(), r["preview"]["h"].as_u64()),
        (Some(2), Some(3))
    );
    assert!(!config_text(&t).contains("imaging."));
    assert_eq!(
        store_files(&t)
            .iter()
            .filter(|n| !n.starts_with("starter-"))
            .count(),
        0
    );

    // image: contour at 128 (the fixture's shape), and a picture at 16 and 480
    let f = fix("ipc_imaging_image.json");
    let r = ok(&t, "imaging.image", f["params"].clone()).await;
    assert_eq!(keys(&r), keys(&f["result"]));
    assert_eq!((r["w"].as_u64(), r["h"].as_u64()), (Some(128), Some(128)));
    let png = b64_decode(r["png_base64"].as_str().unwrap());
    assert_eq!(&png[16..24], &[0, 0, 0, 128, 0, 0, 0, 128]);
    assert_eq!(png[25], 2, "8-bit RGB");
    assert_eq!(
        ok(&t, "imaging.image", json!({"id": "contour"})).await,
        r,
        "size defaults to 128"
    );
    let id = ok(&t, "imaging.add", json!({"path": lake(&t)})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for size in [16u64, 480] {
        let r = ok(&t, "imaging.image", json!({"id": id, "size": size})).await;
        assert_eq!((r["w"].as_u64(), r["h"].as_u64()), (Some(size), Some(size)));
    }
    t.t.shutdown().await;
}

fn b64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let t = s.trim_end_matches('=').as_bytes();
    let mut out = vec![];
    for c in t.chunks(4) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &x)| n | (u32::from(val(x)) << (18 - 6 * i)));
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    out
}

/// Every error `ipc.md` lists, with its code and `data`.
#[tokio::test]
async fn errors_follow_the_table() {
    let t = start(DEFAULTS);
    let why = |e: &ErrorObject| (e.code, e.data.clone().unwrap_or(Value::Null));
    let bad =
        |key: &str, reason: &str| (code::INVALID_PARAMS, json!({"key": key, "reason": reason}));
    let key = |key: &str| (code::INVALID_PARAMS, json!({"key": key}));
    // paths
    for m in ["imaging.inspect", "imaging.add"] {
        assert_eq!(
            why(&err(&t, m, json!({"path": "relative.png"})).await),
            bad("path", "path")
        );
        let dir = t.pics.path().display().to_string();
        assert_eq!(
            why(&err(&t, m, json!({"path": dir})).await),
            bad("path", "path")
        );
        let gone = t.pics.path().join("gone.png").display().to_string();
        assert_eq!(err(&t, m, json!({"path": gone})).await.code, code::IO_ERROR);
        let txt = picture(&t, "notes.txt", b"not a picture");
        assert_eq!(
            why(&err(&t, m, json!({"path": txt})).await),
            bad("path", "unsupported")
        );
        let mut cut = rgb(64, 48, |_, _| [1, 2, 3]);
        cut.truncate(cut.len() / 2);
        let cut = picture(&t, "cut.png", &cut);
        assert_eq!(
            why(&err(&t, m, json!({"path": cut})).await),
            bad("path", "corrupt")
        );
        let huge = picture(&t, "huge.png", &png(12_001, 1, 0, &vec![0; 12_001]));
        assert_eq!(
            why(&err(&t, m, json!({"path": huge})).await),
            bad("path", "too_large")
        );
        // larger than 64 MiB: refused from its size, before reading
        let big = t.pics.path().join("big.png");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len((64 << 20) + 1).unwrap();
        assert_eq!(
            why(&err(&t, m, json!({"path": big.display().to_string()})).await),
            bad("path", "too_large")
        );
        assert_eq!(why(&err(&t, m, json!({"path": 7})).await), key("path"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = picture(&t, "locked.png", &rgb(4, 4, |_, _| [0; 3]));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let e = err(&t, "imaging.inspect", json!({"path": locked})).await;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(e.code, code::IO_ERROR, "unreadable");
    }
    // add
    let p = lake(&t);
    assert_eq!(why(&err(&t, "imaging.add", json!({})).await), key("path"));
    assert_eq!(
        why(&err(&t, "imaging.add", json!({"path": p, "starter": "orbit"})).await),
        key("starter")
    );
    assert_eq!(
        why(&err(&t, "imaging.add", json!({"starter": "dunes"})).await),
        key("starter")
    );
    assert_eq!(
        why(&err(
            &t,
            "imaging.add",
            json!({"path": p, "crop": {"x": 0, "y": 0, "size": 0}})
        )
        .await),
        bad("crop", "outside")
    );
    assert_eq!(
        why(&err(
            &t,
            "imaging.add",
            json!({"path": p, "crop": {"x": -1, "y": 0, "size": 2}})
        )
        .await),
        key("crop")
    );
    assert_eq!(
        why(&err(&t, "imaging.add", json!({"path": p, "crop": "centre"})).await),
        key("crop")
    );
    // remove
    assert_eq!(
        why(&err(&t, "imaging.remove", json!({"id": "0123456789abcdef"})).await),
        bad("id", "unknown")
    );
    assert_eq!(why(&err(&t, "imaging.remove", json!({})).await), key("id"));
    // set
    assert_eq!(
        why(&err(&t, "imaging.set", json!({})).await),
        key("wallpapers")
    );
    assert_eq!(
        why(&err(&t, "imaging.set", json!({"slot": "global"})).await),
        key("wallpapers")
    );
    assert_eq!(
        why(&err(&t, "imaging.set", json!({"wallpapers": ["tide", "tide"]})).await),
        bad("wallpapers[1]", "duplicate")
    );
    assert_eq!(
        why(&err(&t, "imaging.set", json!({"wallpapers": ["tide", 3]})).await),
        key("wallpapers[1]")
    );
    assert_eq!(
        why(&err(&t, "imaging.set", json!({"wallpapers": "tide"})).await),
        key("wallpapers")
    );
    for r in [1, 59, 604_801] {
        assert_eq!(
            why(&err(&t, "imaging.set", json!({"rotate_s": r})).await),
            key("rotate_s")
        );
    }
    assert_eq!(
        why(&err(&t, "imaging.set", json!({"rotate_s": -1})).await),
        key("rotate_s")
    );
    assert_eq!(
        why(&err(&t, "imaging.set", json!({"scope": "mine"})).await),
        key("scope")
    );
    // slot: bad, or with scope, on every method that takes it
    for m in [
        "imaging.get",
        "imaging.set",
        "imaging.remove",
        "imaging.add",
    ] {
        assert_eq!(
            why(&err(
                &t,
                m,
                json!({"slot": "mine", "rotate_s": 0, "id": "tide", "starter": "tide"})
            )
            .await),
            key("slot"),
            "{m}"
        );
        assert_eq!(
            why(&err(&t, m, json!({"slot": "global", "scope": "global", "rotate_s": 0, "id": "tide", "starter": "tide"})).await),
            key("slot"),
            "{m}"
        );
    }
    // image
    assert_eq!(
        why(&err(&t, "imaging.image", json!({"id": "0123456789abcdef"})).await),
        key("id")
    );
    for s in [0, 15, 481] {
        assert_eq!(
            why(&err(&t, "imaging.image", json!({"id": "contour", "size": s})).await),
            key("size")
        );
    }
    // nothing above changed anything
    assert!(!config_text(&t).contains("imaging."), "{}", config_text(&t));
    assert_eq!(
        store_files(&t)
            .iter()
            .filter(|n| !n.starts_with("starter-"))
            .count(),
        0
    );
    t.t.shutdown().await;
}

/// A list of 64 is full; a stored picture whose file has gone is reported missing, left out of the
/// section, and `imaging.image` of it is `-32004`.
#[tokio::test]
async fn full_lists_and_missing_files() {
    let ids: Vec<String> = (0..64).map(|i| format!("{i:016x}")).collect();
    let list = ids
        .iter()
        .map(|i| format!("\"{i}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let t = start(&format!(
        "[imaging.global]\nwallpapers = [{list}]\nrotate_s = 600\n"
    ));
    let e = err(&t, "imaging.add", json!({"starter": "tide"})).await;
    assert_eq!(
        e.data.unwrap(),
        json!({"key": "wallpapers", "reason": "full"})
    );
    let mut more: Vec<Value> = ids.iter().map(|i| json!(i)).collect();
    more.push(json!("tide"));
    let e = err(&t, "imaging.set", json!({"wallpapers": more})).await;
    assert_eq!(
        e.data.unwrap(),
        json!({"key": "wallpapers", "reason": "full"})
    );
    let g = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(g["wallpapers"].as_array().unwrap().len(), 64);
    assert_eq!(
        g["wallpapers"][3],
        json!({"id": ids[3], "name": "Picture", "starter": false, "sha256": "0".repeat(64), "missing": true})
    );
    // none of them has a file: no wp keys, no interval
    assert_eq!(
        wallpapers(&t.h)
            .unwrap()
            .keys(m80_ipc::api::theme::Scope::Global, Some("contour")),
        WallpaperKeys::default()
    );
    assert_eq!(
        err(&t, "imaging.image", json!({"id": ids[0]})).await.code,
        code::IO_ERROR
    );
    // a missing one can be removed (it is known: listed)
    let g = ok(&t, "imaging.remove", json!({"id": ids[0]})).await;
    assert_eq!(g["wallpapers"].as_array().unwrap().len(), 63);
    t.t.shutdown().await;
}

/// README "The theme's default wallpaper": a never-written slot reads as `[default-wallpaper]`; a theme
/// naming no starter gives no wallpaper; the first add stores `[default, new]`.
#[tokio::test]
async fn the_default_wallpaper_follows_the_theme() {
    let t = start(DEFAULTS);
    feature(&t).ready().await;
    let mut rx = feature(&t).subscribe_notes();
    let n0 = changed(&t);
    ok(&t, "theme.set", json!({"id": "midnight"})).await;
    let f = fix("ipc_imaging_get_default.json");
    assert_shape(
        &ok(&t, "imaging.get", json!({})).await,
        &f["result"],
        &[],
        "default",
    );
    // the theme change changed the default: a notification, changed("theme"), the section names orbit
    let n = note(&mut rx).await;
    assert_eq!(n["wallpapers"][0]["id"], "orbit");
    assert!(changed(&t) > n0);
    let c = theme(&t).section_provider().build().unwrap().unwrap();
    assert_eq!(hex(&c.assets[0].sha256), starter_sha(&t, "orbit"));
    // a user theme naming "dunes" (no starter): no wallpaper
    let mut src =
        fixture("docs/contracts/theme/fixtures/ipc_theme_get.json")["result"]["source"].clone();
    src["id"] = json!("dunes-theme");
    src["name"] = json!("Dunes");
    src["default-wallpaper"] = json!("dunes");
    let file = picture(&t, "dunes.json", &serde_json::to_vec(&src).unwrap());
    ok(&t, "theme.import", json!({"path": file})).await;
    ok(&t, "theme.set", json!({"id": "dunes-theme"})).await;
    let g = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(
        (
            g["wallpapers"].as_array().unwrap().len(),
            g["default"].as_bool()
        ),
        (0, Some(true))
    );
    assert!(theme(&t)
        .section_provider()
        .build()
        .unwrap()
        .unwrap()
        .assets
        .is_empty());
    // back to midnight; the first add stores [orbit, new]
    ok(&t, "theme.set", json!({"id": "midnight"})).await;
    let r = ok(&t, "imaging.add", json!({"path": lake(&t)})).await;
    let id = r["id"].as_str().unwrap();
    let list: Vec<&str> = r["state"]["wallpapers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap())
        .collect();
    assert_eq!(list, ["orbit", id]);
    assert_eq!(r["state"]["default"], false);
    assert!(
        config_text(&t).contains(&format!("wallpapers = [\"orbit\", \"{id}\"]")),
        "{}",
        config_text(&t)
    );
    // now written, a theme change no longer changes it
    ok(&t, "theme.set", json!({"id": "paper"})).await;
    let g = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(g["wallpapers"][0]["id"], "orbit");
    t.t.shutdown().await;
}

fn starter_sha(t: &T, starter: &str) -> String {
    hex(&Sha256::digest(
        std::fs::read(t.walls.path().join(format!("starter-{starter}.m80i"))).unwrap(),
    ))
}

/// README "Scope": `scope` switches theme and wallpapers through the theme feature; `slot` edits a slot
/// without switching (an inactive one: no `changed`, no notification); a scope switch made with
/// `theme.set` is followed by `changed("theme")`.
#[tokio::test]
async fn scope_and_slot() {
    let (t, lake_id) = story().await;
    // scope alone: switches, changes no list (the this-computer slot reads as the global copy)
    let r = ok(&t, "imaging.set", json!({"scope": "this_computer"})).await;
    assert_eq!(
        (r["scope"].as_str(), r["slot"].as_str()),
        (Some("this_computer"), Some("this_computer"))
    );
    assert_eq!(r["wallpapers"].as_array().unwrap().len(), 2);
    assert_eq!(r["rotate_s"], 3600);
    assert_eq!(
        ok(&t, "theme.get", json!({})).await["active"]["scope"],
        "this_computer"
    );
    assert!(
        !config_text(&t).contains("imaging.computers"),
        "{}",
        config_text(&t)
    );
    // the first edit with this computer active stores its own copy
    let r = ok(&t, "imaging.remove", json!({"id": "contour"})).await;
    assert_eq!(r["slot"], "this_computer");
    assert!(
        config_text(&t).contains("[imaging.computers.local]"),
        "{}",
        config_text(&t)
    );
    assert_eq!(
        ok(&t, "imaging.get", json!({"slot": "global"})).await["wallpapers"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // the inactive slot, edited by `slot`: no changed, no notification, the section as it was
    let mut rx = feature(&t).subscribe_notes();
    let (n0, bytes0) = (changed(&t), theme(&t).section_bytes());
    let r = ok(
        &t,
        "imaging.add",
        json!({"starter": "tide", "slot": "global"}),
    )
    .await;
    assert_eq!(
        (
            r["id"].as_str(),
            r["state"]["slot"].as_str(),
            r["state"]["scope"].as_str()
        ),
        (Some("tide"), Some("global"), Some("this_computer"))
    );
    assert_eq!(
        (changed(&t), theme(&t).section_bytes()),
        (n0, bytes0.clone())
    );
    no_note(&mut rx);
    // editing the active slot by naming it is the same as without `slot`
    ok(
        &t,
        "imaging.set",
        json!({"slot": "this_computer", "rotate_s": 60}),
    )
    .await;
    assert!(changed(&t) > n0);
    assert_eq!(note(&mut rx).await["rotate_s"], 60);
    // a scope switch made with theme.set: the global list is in effect, changed("theme") follows
    let n1 = changed(&t);
    ok(&t, "theme.set", json!({"scope": "global"})).await;
    let n = note(&mut rx).await;
    assert_eq!(
        (
            n["scope"].as_str(),
            n["wallpapers"].as_array().unwrap().len()
        ),
        (Some("global"), 3)
    );
    assert!(changed(&t) > n1);
    let keys = wallpapers(&t.h)
        .unwrap()
        .keys(m80_ipc::api::theme::Scope::Global, Some("contour"));
    assert_eq!(keys.wp.len(), 3);
    assert_eq!(keys.rotate_s, 3600);
    // `scope` with an edit: switch, then edit that slot
    let r = ok(
        &t,
        "imaging.remove",
        json!({"id": lake_id, "scope": "this_computer"}),
    )
    .await;
    assert_eq!(
        (r["scope"].as_str(), r["slot"].as_str()),
        (Some("this_computer"), Some("this_computer"))
    );
    assert_eq!(
        theme(&t).active().scope,
        m80_ipc::api::theme::Scope::ThisComputer
    );
    // the lake is still listed by the global slot: kept
    assert!(t.walls.path().join(format!("{lake_id}.m80i")).is_file());
    ok(
        &t,
        "imaging.remove",
        json!({"id": lake_id, "slot": "global"}),
    )
    .await;
    assert!(
        !t.walls.path().join(format!("{lake_id}.m80i")).exists(),
        "no slot lists it any more"
    );
    let lib: Value =
        serde_json::from_slice(&std::fs::read(t.walls.path().join("library.json")).unwrap())
            .unwrap();
    assert_eq!(lib, json!({"format": 1, "names": {}}));
    t.t.shutdown().await;
}

/// The wallpaper ids of a `Wallpapers` value.
fn ids_of(v: &Value) -> Vec<String> {
    v["wallpapers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap().to_owned())
        .collect()
}

/// README "Scope", `slot`: "editing the inactive one changes no section and sends no notification";
/// the cross-stack scenario: `theme set --scope this_computer` then `imaging set` on the global slot
/// leaves the device's wallpaper unchanged. This computer's slot was never written (the switch was
/// made with `theme.set`, as the Computers page does): an edit of the global slot first stores it as
/// the copy it reads as, so this computer keeps what it shows, and a picture only that copy lists
/// stays stored.
#[tokio::test]
async fn an_edit_of_the_global_slot_never_changes_what_this_computer_shows() {
    let (t, lake_id) = story().await;
    let mut rx = feature(&t).subscribe_notes();
    ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    let n = note(&mut rx).await;
    assert_eq!(n["scope"], "this_computer");
    let shown = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(
        (
            ids_of(&shown),
            shown["rotate_s"].clone(),
            shown["slot"].clone()
        ),
        (
            vec!["contour".to_owned(), lake_id.clone()],
            json!(3600),
            json!("this_computer")
        )
    );
    let (n0, bytes0) = (changed(&t), theme(&t).section_bytes());
    // the inactive global slot: replaced, then the lake taken out
    let r = ok(
        &t,
        "imaging.set",
        json!({"slot": "global", "wallpapers": ["tide"], "rotate_s": 0}),
    )
    .await;
    assert_eq!(
        (ids_of(&r), r["slot"].clone(), r["scope"].clone()),
        (
            vec!["tide".to_owned()],
            json!("global"),
            json!("this_computer")
        )
    );
    assert_eq!(
        ok(&t, "imaging.get", json!({})).await,
        shown,
        "this computer shows the same"
    );
    assert_eq!(
        (changed(&t), theme(&t).section_bytes()),
        (n0, bytes0.clone()),
        "no section change"
    );
    no_note(&mut rx);
    assert!(
        config_text(&t).contains("[imaging.computers.local]"),
        "this computer's slot is stored as the copy: {}",
        config_text(&t)
    );
    // a picture this computer's copy lists stays stored when the global slot drops it
    ok(
        &t,
        "imaging.add",
        json!({"path": field(&t), "slot": "global"}),
    )
    .await;
    assert!(t.walls.path().join(format!("{lake_id}.m80i")).is_file());
    assert_eq!(ok(&t, "imaging.get", json!({})).await, shown);
    assert_eq!((changed(&t), theme(&t).section_bytes()), (n0, bytes0));
    no_note(&mut rx);
    // after a restart too
    let t = restart(t).await;
    feature(&t).ready().await;
    assert_eq!(
        ids_of(&ok(&t, "imaging.get", json!({})).await),
        ids_of(&shown)
    );
    t.t.shutdown().await;
}

/// A config written before this version: this computer's scope is active (the theme's slots) and its
/// wallpaper slot was never written, so it reads as the global one. A start writes nothing; the first
/// edit of the global slot stores the copy first, so what this computer shows does not change.
#[tokio::test]
async fn an_upgraded_config_with_a_never_written_slot_keeps_what_this_computer_shows() {
    let config = "[theme]\nscope = \"this_computer\"\nglobal = \"graphite\"\n\n[theme.computers]\n\
                  local = \"graphite\"\n\n[imaging.global]\nwallpapers = [\"contour\", \"phase\"]\n\
                  rotate_s = 600\n";
    let t = start(config);
    feature(&t).ready().await;
    assert_eq!(config_text(&t), config, "a start writes nothing");
    let shown = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(
        (
            ids_of(&shown),
            shown["scope"].clone(),
            shown["default"].clone()
        ),
        (
            vec!["contour".to_owned(), "phase".to_owned()],
            json!("this_computer"),
            json!(false)
        )
    );
    let mut rx = feature(&t).subscribe_notes();
    let (n0, bytes0) = (changed(&t), theme(&t).section_bytes());
    ok(
        &t,
        "imaging.set",
        json!({"slot": "global", "wallpapers": ["contour"]}),
    )
    .await;
    assert_eq!(ok(&t, "imaging.get", json!({})).await, shown);
    assert_eq!((changed(&t), theme(&t).section_bytes()), (n0, bytes0));
    no_note(&mut rx);
    assert_eq!(
        ids_of(&ok(&t, "imaging.get", json!({"slot": "global"})).await),
        ["contour"]
    );
    assert!(
        config_text(&t).contains(
            "[imaging.computers.local]\nwallpapers = [\"contour\", \"phase\"]\nrotate_s = 600"
        ),
        "{}",
        config_text(&t)
    );
    t.t.shutdown().await;
}

/// Both slots never written: this computer reads the theme's default through the global slot. The first
/// write of the global slot while this computer's scope is active stores this computer's slot as the
/// list it showed (the theme's starter), so the device keeps it; that slot is written from then on.
#[tokio::test]
async fn the_first_write_of_the_global_slot_keeps_this_computers_default() {
    let t = start(DEFAULTS);
    feature(&t).ready().await;
    let mut rx = feature(&t).subscribe_notes();
    ok(&t, "theme.set", json!({"scope": "this_computer"})).await;
    assert_eq!(note(&mut rx).await["scope"], "this_computer");
    let shown = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(
        (ids_of(&shown), shown["default"].clone()),
        (vec!["contour".to_owned()], json!(true))
    );
    let (n0, bytes0) = (changed(&t), theme(&t).section_bytes());
    let r = ok(
        &t,
        "imaging.add",
        json!({"starter": "tide", "slot": "global"}),
    )
    .await;
    assert_eq!(ids_of(&r["state"]), ["contour", "tide"]);
    let now = ok(&t, "imaging.get", json!({})).await;
    assert_eq!(
        (ids_of(&now), now["default"].clone()),
        (vec!["contour".to_owned()], json!(false)),
        "the same list, now written"
    );
    assert_eq!(
        (changed(&t), theme(&t).section_bytes()),
        (n0, bytes0),
        "no section change"
    );
    // the one thing that changed for this computer is `default` (its slot is written now, so a theme
    // change no longer changes its wallpaper): the notification says so, with the same list
    let n = note(&mut rx).await;
    assert_eq!(
        (ids_of(&n), n["slot"].clone(), n["default"].clone()),
        (
            vec!["contour".to_owned()],
            json!("this_computer"),
            json!(false)
        )
    );
    no_note(&mut rx);
    ok(&t, "theme.set", json!({"id": "midnight"})).await;
    assert_eq!(ids_of(&ok(&t, "imaging.get", json!({})).await), ["contour"]);
    t.t.shutdown().await;
}

/// A restart keeps the slots, the pictures and their names.
#[tokio::test]
async fn a_restart_keeps_slots_and_pictures() {
    let (t, lake_id) = story().await;
    ok(
        &t,
        "imaging.set",
        json!({"scope": "this_computer", "wallpapers": ["fold", lake_id], "rotate_s": 86_400}),
    )
    .await;
    let (g, s) = (
        ok(&t, "imaging.get", json!({})).await,
        ok(&t, "imaging.get", json!({"slot": "global"})).await,
    );
    let section = theme(&t).section_bytes();
    let t = restart(t).await;
    assert_eq!(ok(&t, "imaging.get", json!({})).await, g);
    assert_eq!(ok(&t, "imaging.get", json!({"slot": "global"})).await, s);
    assert_eq!(g["wallpapers"][1]["name"], "Lake at dusk");
    assert_eq!(theme(&t).section_bytes(), section);
    t.t.shutdown().await;
}

/// README "The theme section keys" with the real source: `[A, B]` / 3600 is the theme's own section plus
/// `wp` and `wp_rotate_s` (the theme's encoder, checked byte-exact against `section_theme_wp*.json` by
/// the theme tests) and two assets; one entry without rotation has no `wp_rotate_s`; no entry is
/// `section_graphite.json` byte for byte.
#[tokio::test]
async fn the_keys_reach_the_theme_section() {
    let (t, lake_id) = story().await;
    let graphite = hex_bytes_vec(
        fixture("docs/contracts/theme/fixtures/section_graphite.json")["cbor_hex"]
            .as_str()
            .unwrap(),
    );
    let g = ok(&t, "imaging.get", json!({})).await;
    let sha = |i: usize| hex_bytes(g["wallpapers"][i]["sha256"].as_str().unwrap());
    let c = theme(&t).section_provider().build().unwrap().unwrap();
    let keys = WallpaperKeys {
        wp: vec![sha(0), sha(1)],
        rotate_s: 3600,
        assets: vec![],
    };
    assert_eq!(c.bytes, section::with_wallpaper(&graphite, &keys));
    let want_assets = [
        SectionAsset {
            remote: format!("/cache/wallpapers/{}", hex(&sha(0))),
            sha256: sha(0),
            size: WALLPAPER_BYTES,
            local: t.walls.path().join("starter-contour.m80i"),
        },
        SectionAsset {
            remote: format!("/cache/wallpapers/{}", hex(&sha(1))),
            sha256: sha(1),
            size: WALLPAPER_BYTES,
            local: t.walls.path().join(format!("{lake_id}.m80i")),
        },
    ];
    assert_eq!(c.assets, want_assets);
    for a in &c.assets {
        assert_eq!(
            Sha256::digest(std::fs::read(&a.local).unwrap()).as_slice(),
            a.sha256
        );
    }
    ok(
        &t,
        "imaging.set",
        json!({"wallpapers": [lake_id], "rotate_s": 0}),
    )
    .await;
    let c = theme(&t).section_provider().build().unwrap().unwrap();
    let one = WallpaperKeys {
        wp: vec![sha(1)],
        rotate_s: 0,
        assets: vec![],
    };
    assert_eq!(c.bytes, section::with_wallpaper(&graphite, &one));
    assert_eq!(c.assets.len(), 1);
    ok(
        &t,
        "imaging.set",
        json!({"wallpapers": [], "rotate_s": 3600}),
    )
    .await;
    let c = theme(&t).section_provider().build().unwrap().unwrap();
    assert_eq!(c.bytes, graphite, "no entry: the theme's own section");
    assert!(c.assets.is_empty());
    t.t.shutdown().await;
}

fn hex_bytes_vec(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// `ipc.md` Atomicity: a failed config write (-32004) or a refused scope switch (the theme's error)
/// leaves slots, store and section as they were.
#[cfg(unix)]
#[tokio::test]
async fn a_failed_write_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let (t, _) = story().await;
    let before = (
        ok(&t, "imaging.get", json!({})).await,
        config_text(&t),
        store_files(&t),
        theme(&t).section_bytes(),
        changed(&t),
    );
    let mut rx = feature(&t).subscribe_notes();
    let p = field(&t);
    let dir = t.cfg_dir.path().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let a = call(&t, "imaging.add", json!({"path": p})).await;
    let s = call(&t, "imaging.set", json!({"rotate_s": 600})).await;
    let r = call(&t, "imaging.remove", json!({"id": "contour"})).await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    for e in [a, s, r] {
        assert_eq!(e.unwrap_err().code, code::IO_ERROR);
    }
    let after = (
        ok(&t, "imaging.get", json!({})).await,
        config_text(&t),
        store_files(&t),
        theme(&t).section_bytes(),
        changed(&t),
    );
    assert_eq!(after, before, "the processed picture's file was taken back");
    no_note(&mut rx);
    // an unwritable store: the picture is not stored, nothing else changes
    std::fs::set_permissions(t.walls.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let a = call(&t, "imaging.add", json!({"path": p})).await;
    std::fs::set_permissions(t.walls.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(a.unwrap_err().code, code::IO_ERROR);
    assert_eq!(
        (
            ok(&t, "imaging.get", json!({})).await,
            config_text(&t),
            store_files(&t)
        ),
        (before.0.clone(), before.1.clone(), before.2.clone())
    );
    t.t.shutdown().await;
}

#[tokio::test]
async fn a_refused_scope_switch_undoes_the_slot() {
    // an inline [theme] table: the theme feature cannot rewrite it, so its switch fails (-32004)
    let config = "theme = { scope = \"global\" }\n[imaging]\n";
    let t = start(config);
    let g = ok(&t, "imaging.get", json!({})).await;
    let e = err(
        &t,
        "imaging.set",
        json!({"scope": "this_computer", "wallpapers": ["fold"]}),
    )
    .await;
    assert_eq!(e.code, code::IO_ERROR, "the theme's error: {e:?}");
    assert!(
        !config_text(&t).contains("computers"),
        "the slot write was undone: {}",
        config_text(&t)
    );
    assert!(config_text(&t).contains("theme = { scope = \"global\" }"));
    assert_eq!(ok(&t, "imaging.get", json!({})).await, g);
    assert_eq!(theme(&t).active().scope, m80_ipc::api::theme::Scope::Global);
    t.t.shutdown().await;
}

/// The `imaging` topic: the state on subscribe, then each change once.
#[tokio::test]
async fn the_topic_sends_the_state_on_subscribe() {
    let (t, _) = story().await;
    let (tx, mut out) = tokio::sync::mpsc::channel(16);
    let task = m80d::Feature::subscribe(feature(&t), &t.h, "imaging", tx).unwrap();
    let first: Value = serde_json::from_str(
        &timeout(Duration::from_secs(30), out.recv())
            .await
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(first["method"], "imaging");
    assert_eq!(first["params"], ok(&t, "imaging.get", json!({})).await);
    ok(&t, "imaging.set", json!({"rotate_s": 600})).await;
    let next: Value = serde_json::from_str(
        &timeout(Duration::from_secs(30), out.recv())
            .await
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(next["params"]["rotate_s"], 600);
    // the same values again: no change, no notification
    ok(&t, "imaging.set", json!({"rotate_s": 600})).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(out.try_recv().is_err());
    task.abort();
    t.t.shutdown().await;
}

/// README "Acceptance tests" IPC limits: `imaging.image {"size": 480}` of a noise picture and
/// `imaging.inspect` of a 12,000 x 4,000 noise PNG each fit in one IPC line (< 1 MiB).
#[tokio::test]
async fn the_largest_results_fit_one_ipc_line() {
    let t = start(DEFAULTS);
    let line = |method: &str, v: &Value| {
        serde_json::to_string(
            &json!({"jsonrpc": "2.0", "id": 4_294_967_295u64, "result": v, "method": method}),
        )
        .unwrap()
        .len()
    };
    let n = noise(5);
    let p = picture(
        &t,
        "noise.png",
        &rgb(480, 480, |x, y| {
            let v = n(x, y);
            [v as u8, (v >> 8) as u8, (v >> 16) as u8]
        }),
    );
    let id = ok(&t, "imaging.add", json!({"path": p})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = ok(&t, "imaging.image", json!({"id": id, "size": 480})).await;
    assert!(
        line("imaging.image", &r) < 1 << 20,
        "{}",
        line("imaging.image", &r)
    );
    assert!(
        line("imaging.image", &r) > 700_000,
        "a noise picture does not compress"
    );
    let n = noise(9);
    let samples: Vec<u8> = (0..4_000u32)
        .flat_map(|y| (0..12_000u32).map(move |x| (x, y)))
        .map(|(x, y)| n(x, y) as u8)
        .collect();
    let p = picture(&t, "wide.png", &png(12_000, 4_000, 0, &samples));
    drop(samples);
    let r = ok(&t, "imaging.inspect", json!({"path": p})).await;
    assert_eq!(
        (r["w"].as_u64(), r["h"].as_u64()),
        (Some(12_000), Some(4_000))
    );
    assert_eq!(
        (r["preview"]["w"].as_u64(), r["preview"]["h"].as_u64()),
        (Some(448), Some(149))
    );
    assert!(line("imaging.inspect", &r) < 1 << 20);
    t.t.shutdown().await;
}

/// The wallpaper-keys seam (`docs/contracts/imaging/README.md` "Seams" S2), as the theme feature
/// reaches it: through the service handle, one registry per service, with the feature's source set.
#[tokio::test]
async fn imaging_wallpapers_seam_is_reachable_through_the_handle() {
    let t = common::start(|_| {}, |_| {});
    let w = wallpapers(&t.h).expect("the imaging feature is registered");
    assert!(
        Arc::ptr_eq(&w, &wallpapers(&t.h).unwrap()),
        "one registry per service"
    );
    // the shared harness writes the slot empty: no wallpaper keys, so the theme section is as before
    t.h.feature::<ImagingFeature>().unwrap().ready().await;
    assert_eq!(
        w.keys(m80_ipc::api::theme::Scope::Global, Some("contour")),
        WallpaperKeys::default()
    );
    let g = m80d::ipc::dispatch(&t.h, "imaging.get", None)
        .await
        .unwrap();
    assert_eq!(
        (
            g["wallpapers"].as_array().unwrap().len(),
            g["default"].as_bool()
        ),
        (0, Some(false))
    );
    assert_eq!(g["starters"].as_array().unwrap().len(), 6);
    assert!(
        Path::new(&t.private.data_dir().join("wallpapers/starter-contour.m80i")).is_file(),
        "the private store"
    );
    t.shutdown().await;
}
