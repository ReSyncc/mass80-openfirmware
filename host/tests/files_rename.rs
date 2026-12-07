//! files.rename and RENAME (`docs/contracts/gaps1/README.md` "Row 24"; acceptance tests
//! "gaps1-files-host"), loading the gaps1 fixtures (`files_rename_cases.json`,
//! `ipc_files_rename*.json`):
//!
//! * m80-sim runs every case of the case table on its directory, and the same checks on a
//!   case-sensitive card model (names compare as FAT compares them on any host file system);
//! * m80d's `files.rename` answers the fixtures; every case end to end against m80-sim, the cases it
//!   refuses itself (`-32602`) with nothing sent; ERR 1 → `-32003`; not linked → `-32000`; no
//!   `files` capability → `-32003`.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::chan::files::{method as fm, rename as rn, Rename};
use m80_proto::chan::FILES;
use m80_proto::msg::{ErrPayload, Message};
use m80_sim::chan::files as simfiles;
use m80_sim::sd::{plan_rename, CardTree, DevErr, RenamePlan, SdCard};
use m80d::features::files::FilesFeature;
use serde_json::{json, Value};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> Value {
    let p = repo().join("docs/contracts/gaps1/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn cases() -> (Vec<String>, Vec<Value>) {
    let f = fixture("files_rename_cases.json");
    let before = f["before"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect();
    (before, f["cases"].as_array().unwrap().clone())
}

fn strings(v: &Value) -> Vec<String> {
    let mut l: Vec<String> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect();
    l.sort();
    l
}

/// Lays out `paths` (a trailing `/` is a directory, everything else an empty file) under `root`.
fn lay_out(root: &Path, paths: &[String]) {
    for p in paths {
        let host = root.join(p.trim_start_matches('/').trim_end_matches('/'));
        if p.ends_with('/') {
            std::fs::create_dir_all(&host).unwrap();
        } else {
            std::fs::create_dir_all(host.parent().unwrap()).unwrap();
            std::fs::write(&host, b"").unwrap();
        }
    }
}

/// What `root` holds, in the fixture's notation (sorted).
fn card_paths(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let rel = format!("/{}", p.strip_prefix(root).unwrap().to_str().unwrap());
            if e.file_type().unwrap().is_dir() {
                out.push(format!("{rel}/"));
                walk(root, &p, out);
            } else {
                out.push(rel);
            }
        }
    }
    let mut out = vec![];
    walk(root, root, &mut out);
    out.sort();
    out
}

/// The case's expected ERR, as `(code, message or prefix, exact)`.
fn expected_err(result: &Value) -> Option<(u64, String, bool)> {
    if result == "ok" {
        return None;
    }
    let code = result["code"].as_u64().unwrap();
    match (result["msg"].as_str(), result["msg_prefix"].as_str()) {
        (Some(m), _) => Some((code, m.to_owned(), true)),
        (None, Some(p)) => Some((code, p.to_owned(), false)),
        _ => panic!("case result {result}"),
    }
}

fn check_err(name: &str, got: &DevErr, want: &(u64, String, bool)) {
    assert_eq!(u64::from(got.0.code()), want.0, "{name}: {got:?}");
    if want.2 {
        assert_eq!(got.1, want.1, "{name}");
    } else {
        assert!(got.1.starts_with(&want.1), "{name}: {got:?}");
        assert!(
            got.1.len() > want.1.len(),
            "{name}: the rule's text follows"
        );
    }
}

fn req(from: &str, to: &str) -> Vec<u8> {
    Rename {
        from: from.into(),
        to: to.into(),
    }
    .encode()
}

// ---------------------------------------------------------------------------------------------
// m80-sim

/// Every case of the table on the sim's directory (the host file system), the card reset to
/// `before` each time.
#[test]
fn the_sim_runs_every_case_on_its_directory() {
    let (before, cases) = cases();
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let sd = SdCard::new(dir.path().to_path_buf(), 1 << 30).unwrap();
        lay_out(sd.root(), &before);
        assert_eq!(card_paths(sd.root()), strings(&fixture_before()), "{name}");
        let r = sd.rename(&req(c["from"].as_str().unwrap(), c["to"].as_str().unwrap()));
        match expected_err(&c["result"]) {
            None => assert!(r.is_ok(), "{name}: {r:?}"),
            Some(want) => check_err(name, &r.unwrap_err(), &want),
        }
        assert_eq!(card_paths(sd.root()), strings(&c["after"]), "{name}");
    }
}

fn fixture_before() -> Value {
    fixture("files_rename_cases.json")["before"].clone()
}

/// A case-sensitive card model: what a Linux host's directory looks like to [`plan_rename`] (one
/// name per entry, compared byte for byte by the "file system").
#[derive(Debug, Default)]
struct CaseSensitive {
    /// Host directory → its entries (name, is_dir).
    dirs: BTreeMap<PathBuf, Vec<(String, bool)>>,
}

impl CardTree for CaseSensitive {
    fn entries(&self, dir: &Path) -> Option<Vec<(String, bool)>> {
        self.dirs.get(dir).cloned()
    }
}

impl CaseSensitive {
    fn new(root: &Path, paths: &[String]) -> CaseSensitive {
        let mut m = CaseSensitive::default();
        m.dirs.insert(root.to_path_buf(), vec![]);
        for p in paths {
            let is_dir = p.ends_with('/');
            let host = root.join(p.trim_start_matches('/').trim_end_matches('/'));
            let parent = host.parent().unwrap().to_path_buf();
            let name = host.file_name().unwrap().to_str().unwrap().to_owned();
            m.dirs.entry(parent).or_default().push((name, is_dir));
            if is_dir {
                m.dirs.entry(host).or_default();
            }
        }
        m
    }

    /// Moves `src` (and everything below it) to `dst`, as `rename(2)` does.
    fn apply(&mut self, src: &Path, dst: &Path) {
        let (sp, sn) = (
            src.parent().unwrap(),
            src.file_name().unwrap().to_str().unwrap(),
        );
        let list = self.dirs.get_mut(sp).unwrap();
        let i = list.iter().position(|(n, _)| n == sn).unwrap();
        let (_, is_dir) = list.remove(i);
        let dn = dst.file_name().unwrap().to_str().unwrap().to_owned();
        self.dirs
            .get_mut(dst.parent().unwrap())
            .unwrap()
            .push((dn, is_dir));
        if is_dir {
            let moved: Vec<PathBuf> = self
                .dirs
                .keys()
                .filter(|k| k.starts_with(src))
                .cloned()
                .collect();
            for k in moved {
                let v = self.dirs.remove(&k).unwrap();
                self.dirs.insert(dst.join(k.strip_prefix(src).unwrap()), v);
            }
        }
    }

    fn paths(&self, root: &Path) -> Vec<String> {
        let mut out = vec![];
        for (dir, list) in &self.dirs {
            for (n, is_dir) in list {
                let rel = format!(
                    "/{}",
                    dir.join(n).strip_prefix(root).unwrap().to_str().unwrap()
                );
                out.push(if *is_dir { format!("{rel}/") } else { rel });
            }
        }
        out.sort();
        out
    }
}

/// The same checks on a case-sensitive card: `DESK.JPG` is taken by `desk.jpg`, a change of case
/// only renames, and every other case gives the table's answer.
#[test]
fn the_sim_answers_the_same_on_a_case_sensitive_card() {
    let (before, cases) = cases();
    let root = Path::new("/card");
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let mut card = CaseSensitive::new(root, &before);
        let r = plan_rename(
            &card,
            root,
            c["from"].as_str().unwrap(),
            c["to"].as_str().unwrap(),
        );
        match (expected_err(&c["result"]), r) {
            (None, Ok(RenamePlan::Nothing)) => {}
            (None, Ok(RenamePlan::Move { src, dst })) => card.apply(&src, &dst),
            (Some(want), Err(e)) => check_err(name, &e, &want),
            (want, got) => panic!("{name}: wanted {want:?}, got {got:?}"),
        }
        assert_eq!(card.paths(root), strings(&c["after"]), "{name}");
    }
    // a name that exists only in another case is found where FAT would find it
    let card = CaseSensitive::new(root, &["/Docs/".into(), "/Docs/a.txt".into()]);
    assert_eq!(
        plan_rename(&card, root, "/docs/A.TXT", "/b.txt"),
        Ok(RenamePlan::Move {
            src: root.join("Docs/a.txt"),
            dst: root.join("b.txt")
        })
    );
    assert_eq!(
        plan_rename(&card, root, "/b.txt", "/DOCS/x").unwrap_err().1,
        rn::NOT_FOUND
    );
}

// ---------------------------------------------------------------------------------------------
// m80d

fn files(t: &Harness) -> &FilesFeature {
    t.h.feature_ref::<FilesFeature>()
}

async fn call(t: &Harness, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, "files.rename", Some(params)).await
}

fn renames(t: &Harness) -> u64 {
    t.sim.with(|s| s.count(FILES, fm::RENAME))
}

/// Replaces the card's content with `paths`.
fn reset_card(t: &Harness, paths: &[String]) {
    for e in std::fs::read_dir(t.sim.root()).unwrap().flatten() {
        let p = e.path();
        if e.file_type().unwrap().is_dir() {
            std::fs::remove_dir_all(p).unwrap();
        } else {
            std::fs::remove_file(p).unwrap();
        }
    }
    lay_out(t.sim.root(), paths);
}

#[tokio::test(start_paused = true)]
async fn files_rename_answers_the_fixtures() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let (before, _) = cases();
    reset_card(&t, &before);
    let f = fixture("ipc_files_rename.json");
    let mtime = std::fs::metadata(t.sim.root().join("pictures/desk.jpg"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(call(&t, f["params"].clone()).await.unwrap(), f["result"]);
    assert!(t.sim.root().join("wallpapers/desk.jpg").is_file());
    assert!(!t.sim.root().join("pictures/desk.jpg").exists());
    let moved = std::fs::metadata(t.sim.root().join("wallpapers/desk.jpg"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(mtime, moved, "the timestamp stays");
    assert_eq!(renames(&t), 1);
    // the vector's request, byte for byte
    let wire = Rename {
        from: f["params"]["from"].as_str().unwrap().into(),
        to: f["params"]["to"].as_str().unwrap().into(),
    }
    .encode();
    let vectors = fixture("vectors.json");
    let v = vectors
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "gaps1_files_rename_req")
        .unwrap();
    assert_eq!(m80_proto::to_hex(&wire), v["payload_hex"].as_str().unwrap());

    reset_card(&t, &before);
    let f = fixture("ipc_files_rename_exists_error.json");
    let e = call(&t, f["params"].clone()).await.unwrap_err();
    assert_eq!(e.code, f["error"]["code"].as_i64().unwrap());
    assert_eq!(e.data, Some(f["error"]["data"].clone()));
    assert_eq!(e.message, f["error"]["message"].as_str().unwrap());

    let n = renames(&t);
    let f = fixture("ipc_files_rename_params_error.json");
    let e = call(&t, f["params"].clone()).await.unwrap_err();
    assert_eq!(e.code, f["error"]["code"].as_i64().unwrap());
    assert_eq!(e.data, Some(f["error"]["data"].clone()));
    assert!(e.message.starts_with("to: "), "{}", e.message);
    assert_eq!(renames(&t), n, "nothing sent");
    assert_eq!(card_paths(t.sim.root()), strings(&fixture_before()));
    t.shutdown().await;
}

/// Every case of the table through m80d: the bad paths and `/` are refused by the service with
/// `-32602` and its key and never sent; every other case is the device's answer (`{}`, or `-32001`
/// with its code and message) and leaves the card as the table says.
#[tokio::test(start_paused = true)]
async fn every_case_end_to_end() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let (before, cases) = cases();
    let mut by_service = 0;
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        reset_card(&t, &before);
        let (from, to) = (c["from"].as_str().unwrap(), c["to"].as_str().unwrap());
        let refused_here = [("from", from), ("to", to)].into_iter().find_map(|(k, p)| {
            (m80_proto::chan::files::validate_path(p).is_err() || p == "/").then_some(k)
        });
        let sent = renames(&t);
        let r = call(&t, json!({"from": from, "to": to})).await;
        match (refused_here, expected_err(&c["result"])) {
            (Some(key), _) => {
                let e = r.unwrap_err();
                assert_eq!(e.code, code::INVALID_PARAMS, "{name}: {e:?}");
                assert_eq!(e.data, Some(json!({"key": key})), "{name}");
                assert_eq!(renames(&t), sent, "{name}: nothing sent");
                by_service += 1;
            }
            (None, None) => {
                assert_eq!(r.unwrap(), json!({}), "{name}");
                assert_eq!(renames(&t), sent + 1, "{name}");
            }
            (None, Some((dc, msg, exact))) => {
                let e = r.unwrap_err();
                assert_eq!(e.code, code::DEVICE_ERROR, "{name}: {e:?}");
                let d = e.data.unwrap();
                assert_eq!(d["device_code"].as_u64(), Some(dc), "{name}");
                let m = d["device_msg"].as_str().unwrap();
                assert!(
                    if exact { m == msg } else { m.starts_with(&msg) },
                    "{name}: {m}"
                );
            }
        }
        assert_eq!(card_paths(t.sim.root()), strings(&c["after"]), "{name}");
    }
    // bad_from, bad_to, root_from, root_to, reserved_from, reserved_to
    assert_eq!(by_service, 6);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn bad_params_are_refused_before_anything_is_sent() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    for (p, key) in [
        (json!({"from": "/", "to": "/x"}), Some("from")),
        (json!({"from": "/x", "to": "/"}), Some("to")),
        (json!({"from": "x", "to": "/x"}), Some("from")),
        (json!({"from": "/x", "to": "/a//b"}), Some("to")),
        (json!({"from": "/m80tmp/a", "to": "/x"}), Some("from")),
        (json!({"from": "/x"}), None),
        (json!({"from": 1, "to": "/x"}), None),
    ] {
        let e = call(&t, p.clone()).await.unwrap_err();
        assert_eq!(e.code, code::INVALID_PARAMS, "{p}");
        assert_eq!(
            e.data.map(|d| d["key"].clone()),
            key.map(|k| json!(k)),
            "{p}"
        );
    }
    assert_eq!(renames(&t), 0);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_firmware_without_rename_is_32003() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    write_file(t.sim.root(), "a.txt", b"a");
    simfiles::set_legacy(&t.sim, true);
    let e = call(&t, json!({"from": "/a.txt", "to": "/b.txt"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::UNSUPPORTED, "{e:?}");
    assert_eq!(renames(&t), 1, "asked once");
    assert!(t.sim.root().join("a.txt").exists());
    // the sim's answer is the golden one
    let r = t.sim.with(|s| s.sd.rename(&req("/a.txt", "/b.txt")));
    assert!(r.is_ok(), "the card itself can");
    simfiles::set_legacy(&t.sim, false);
    call(&t, json!({"from": "/b.txt", "to": "/a.txt"}))
        .await
        .unwrap();
    assert!(t.sim.root().join("a.txt").exists());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn no_card_not_linked_and_no_files_capability() {
    // no SD card: ERR 4 as for every files method
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.update(|s| s.sd.absent = true);
    let e = call(&t, json!({"from": "/a", "to": "/b"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::DEVICE_ERROR);
    assert_eq!(e.data.unwrap()["device_code"], 4);
    // not linked
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    tokio::time::timeout(
        Duration::from_secs(600),
        rx.wait_for(|s| s.linked().is_none()),
    )
    .await
    .unwrap()
    .unwrap();
    let e = files(&t).rename(&t.h, "/a", "/b").await.unwrap_err();
    assert_eq!(e.to_rpc().code, code::NOT_LINKED);
    t.shutdown().await;

    // a device without the files capability
    let t = start(|sc| sc.caps.retain(|c| c != "files"), |_| {});
    t.linked(1).await;
    let e = call(&t, json!({"from": "/a", "to": "/b"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::UNSUPPORTED);
    assert_eq!(renames(&t), 0);
    t.shutdown().await;
}

/// The golden ERR payloads of the vectors are what m80-sim answers for the same cases.
#[test]
fn the_sims_errors_are_the_golden_payloads() {
    let vectors = fixture("vectors.json");
    let payload = |n: &str| {
        let v = vectors
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == n)
            .unwrap();
        m80_proto::from_hex(v["payload_hex"].as_str().unwrap()).unwrap()
    };
    let (before, _) = cases();
    for (vector, from, to) in [
        ("gaps1_files_rename_not_found_err", "/nope.txt", "/yes.txt"),
        (
            "gaps1_files_rename_exists_err",
            "/notes.txt",
            "/pictures/desk.jpg",
        ),
        (
            "gaps1_files_rename_no_parent_err",
            "/notes.txt",
            "/archive/notes.txt",
        ),
        (
            "gaps1_files_rename_inside_err",
            "/pictures",
            "/pictures/old/pictures",
        ),
        ("gaps1_files_rename_root_err", "/", "/x"),
        ("gaps1_files_rename_reserved_err", "/m80tmp", "/x"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let sd = SdCard::new(dir.path().to_path_buf(), 1 << 30).unwrap();
        lay_out(sd.root(), &before);
        let e = sd.rename(&req(from, to)).unwrap_err();
        assert_eq!(
            m80_proto::to_hex(&e.encode()),
            m80_proto::to_hex(&payload(vector)),
            "{vector}"
        );
        ErrPayload::decode(&e.encode()).unwrap();
    }
}
