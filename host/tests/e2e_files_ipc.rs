//! `files.*` over the real IPC socket, checked against the contract fixtures
//! (`docs/contracts/files/fixtures/ipc_*.json`): every fixture parses into the `m80_ipc` types and
//! serialises back unchanged; live results, notifications and errors have the fixtures' shapes;
//! error mapping (JSON-RPC codes, `data.key`, device codes); `xfer_id` correlation across
//! clients; the notification method is `transfers` (no `transfer.progress`). Real clock (socket
//! I/O and paused time do not mix).

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use common::*;
use m80_ipc::api::files::{
    FileStat, FilesCancelParams, FilesDeleteParams, FilesList, FilesListParams, FilesPathParams,
    FilesPullParams, FilesPushParams, FilesPushResult, Transfer, TransfersList, XferState,
};
use m80_ipc::api::{method, Empty, Topic};
use m80_ipc::local::Listener;
use m80_ipc::rpc::{code, ErrorObject, Notification};
use m80_ipc::{Client, ClientError};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/contracts/files/fixtures")
}

fn fixture(name: &str) -> Value {
    let p = fixture_dir().join(name);
    let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Parses a fixture as `$t` and checks that it serialises back to the same JSON.
macro_rules! round_trip {
    ($t:ty, $name:expr) => {{
        let name: &str = &$name;
        let v = fixture(name);
        let t: $t = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(serde_json::to_value(&t).unwrap(), v, "{name} round trip");
        t
    }};
}

/// Object keys of a JSON value, recursively for nested objects / first array element.
fn shape(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), shape(v))).collect()),
        Value::Array(a) => Value::Array(a.first().map(shape).into_iter().collect()),
        Value::Number(_) => json!("number"),
        Value::String(_) => json!("string"),
        Value::Bool(_) => json!("bool"),
        Value::Null => json!("null"),
    }
}

#[test]
fn every_contract_fixture_matches_the_ipc_types() {
    let mut seen = BTreeSet::new();
    let mut check = |name: &str| {
        seen.insert(name.to_owned());
        name.to_owned()
    };
    round_trip!(FilesListParams, &check("ipc_files_list_params.json"));
    let l: FilesList = round_trip!(FilesList, &check("ipc_files_list_result.json"));
    assert!(!l.truncated && l.entries.iter().any(|e| e.dir));
    let l: FilesList = round_trip!(FilesList, &check("ipc_files_list_truncated_result.json"));
    assert!(l.truncated);
    round_trip!(FilesPathParams, &check("ipc_files_stat_params.json"));
    round_trip!(FileStat, &check("ipc_files_stat_result.json"));
    round_trip!(FilesPathParams, &check("ipc_files_mkdir_params.json"));
    let d: FilesDeleteParams =
        round_trip!(FilesDeleteParams, &check("ipc_files_delete_params.json"));
    assert_eq!(d.recursive, Some(true));
    round_trip!(FilesPushParams, &check("ipc_files_push_params.json"));
    round_trip!(FilesPushResult, &check("ipc_files_push_result.json"));
    round_trip!(FilesPullParams, &check("ipc_files_pull_params.json"));
    round_trip!(FilesPushResult, &check("ipc_files_pull_result.json"));
    round_trip!(FilesCancelParams, &check("ipc_files_cancel_params.json"));
    round_trip!(Empty, &check("ipc_files_empty_result.json"));
    let l: TransfersList = round_trip!(TransfersList, &check("ipc_files_transfers_result.json"));
    assert!(l.transfers.windows(2).all(|w| w[0].xfer_id < w[1].xfer_id));
    for (f, state) in [
        ("ipc_transfer_queued.json", XferState::Queued),
        ("ipc_transfer_running.json", XferState::Running),
        ("ipc_transfer_done.json", XferState::Done),
        ("ipc_transfer_failed.json", XferState::Failed),
        ("ipc_transfer_failed_local.json", XferState::Failed),
        ("ipc_transfer_cancelled.json", XferState::Cancelled),
    ] {
        let t: Transfer = round_trip!(Transfer, &check(f));
        assert_eq!(t.state, state, "{f}");
        assert_eq!(t.error.is_some(), state == XferState::Failed, "{f}");
    }
    // a device rejection carries the device code, a local failure the JSON-RPC code
    let t: Transfer = round_trip!(Transfer, "ipc_transfer_failed.json");
    assert_eq!(t.error.unwrap().code, 7);
    let t: Transfer = round_trip!(Transfer, "ipc_transfer_failed_local.json");
    assert_eq!(t.error.unwrap().code, code::IO_ERROR);
    let seq: Vec<Notification> = round_trip!(
        Vec<Notification>,
        &check("ipc_transfers_sequence_push.json")
    );
    assert!(seq.iter().all(|n| n.method == "transfers"));
    for (f, c) in [
        ("ipc_files_error_device.json", code::DEVICE_ERROR),
        ("ipc_files_error_not_linked.json", code::NOT_LINKED),
        ("ipc_files_error_unsupported.json", code::UNSUPPORTED),
        ("ipc_files_error_io.json", code::IO_ERROR),
        ("ipc_files_error_invalid_params.json", code::INVALID_PARAMS),
    ] {
        let e: ErrorObject = round_trip!(ErrorObject, &check(f));
        assert_eq!(e.code, c, "{f}");
    }
    // no fixture is left unchecked
    for e in std::fs::read_dir(fixture_dir()).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        if n.starts_with("ipc_") && n.ends_with(".json") {
            assert!(seen.contains(&n), "fixture {n} not checked");
        }
    }
}

struct Ipc {
    t: Harness,
    path: String,
    _dir: tempfile::TempDir,
    stop: CancellationToken,
}

async fn setup(tag: &str, sim_cfg: impl FnOnce(&mut m80_sim::SimConfig)) -> Ipc {
    let t = start(sim_cfg, |_| {});
    t.linked(1).await;
    let dir = tempfile::tempdir().unwrap();
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-files-{tag}-{}", std::process::id())
    } else {
        dir.path().join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    Ipc {
        t,
        path,
        _dir: dir,
        stop,
    }
}

impl Ipc {
    async fn client(&self) -> Client {
        Client::connect(&self.path).await.unwrap()
    }

    async fn done(self) {
        self.stop.cancel();
        self.t.shutdown().await;
    }
}

async fn raw(c: &Client, m: &str, p: Value) -> Result<Value, ErrorObject> {
    match c.call_raw(m, p).await {
        Ok(v) => Ok(v),
        Err(ClientError::Rpc(o)) => Err(o),
        Err(e) => panic!("{m}: {e}"),
    }
}

/// The notifications of transfer `id` up to and including its terminal one.
async fn follow(rx: &mut mpsc::Receiver<Notification>, id: u64) -> Vec<Notification> {
    let mut v = vec![];
    loop {
        let n = timeout(Duration::from_secs(60), rx.recv())
            .await
            .expect("no transfers notification")
            .expect("connection closed");
        assert_ne!(n.method, "transfer.progress", "legacy notification sent");
        if n.method != "transfers" || n.params["xfer_id"] != id {
            continue;
        }
        let end = n.params["state"] != "queued" && n.params["state"] != "running";
        v.push(n);
        if end {
            return v;
        }
    }
}

#[tokio::test]
async fn methods_over_ipc_have_the_contract_shapes() {
    let s = setup("shapes", |_| {}).await;
    let mut c = s.client().await;
    let mut notes = c.take_notifications().unwrap();
    c.subscribe(&[Topic::Transfers]).await.unwrap();
    let root = s.t.sim.root().to_path_buf();
    write_file(&root, "wallpapers/cat.png", &bytes(48_213, 1));
    write_file(&root, "wallpapers/dog.jpg", &bytes(100_000, 2));
    std::fs::create_dir_all(root.join("wallpapers/archive")).unwrap();

    // list / stat / mkdir / delete, params shaped like the fixtures
    let r = raw(
        &c,
        method::FILES_LIST,
        fixture("ipc_files_list_params.json"),
    )
    .await
    .unwrap();
    assert_eq!(shape(&r), shape(&fixture("ipc_files_list_result.json")));
    let names: Vec<_> = r["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, vec!["archive", "cat.png", "dog.jpg"]);
    let r = raw(
        &c,
        method::FILES_LIST,
        json!({"path": "/wallpapers", "limit": 2}),
    )
    .await
    .unwrap();
    assert_eq!(
        shape(&r),
        shape(&fixture("ipc_files_list_truncated_result.json"))
    );
    assert_eq!(r["truncated"], true);
    let r = raw(
        &c,
        method::FILES_STAT,
        fixture("ipc_files_stat_params.json"),
    )
    .await
    .unwrap();
    assert_eq!(shape(&r), shape(&fixture("ipc_files_stat_result.json")));
    assert_eq!(r["size"], 48_213);
    let empty = fixture("ipc_files_empty_result.json");
    let r = raw(
        &c,
        method::FILES_MKDIR,
        fixture("ipc_files_mkdir_params.json"),
    )
    .await
    .unwrap();
    assert_eq!(r, empty);
    assert!(root.join("wallpapers/archive/2026").is_dir());
    let r = raw(
        &c,
        method::FILES_DELETE,
        fixture("ipc_files_delete_params.json"),
    )
    .await
    .unwrap();
    assert_eq!(r, empty);
    assert!(!root.join("wallpapers/archive").exists());

    // push + pull (fixture params with local paths of this machine)
    let tmp = tempfile::tempdir().unwrap();
    let up = write_file(tmp.path(), "cat2.png", &bytes(30_000, 3));
    let mut p = fixture("ipc_files_push_params.json");
    p["local"] = json!(up.to_str().unwrap());
    let r = raw(&c, method::FILES_PUSH, p).await.unwrap();
    assert_eq!(shape(&r), shape(&fixture("ipc_files_push_result.json")));
    let push_id = r["xfer_id"].as_u64().unwrap();
    let seq = follow(&mut notes, push_id).await;
    let fixture_seq = fixture("ipc_transfers_sequence_push.json");
    let states: Vec<_> = seq.iter().map(|n| n.params["state"].clone()).collect();
    assert_eq!(states.first(), Some(&json!("queued")));
    assert_eq!(states.last(), Some(&json!("done")));
    for n in &seq {
        let want = &fixture_seq[1]; // a `running` line
        assert_eq!(
            shape(&serde_json::to_value(n).unwrap()),
            shape(want),
            "notification line shape"
        );
    }
    assert_eq!(
        std::fs::read(root.join("wallpapers/cat.png")).unwrap(),
        std::fs::read(&up).unwrap(),
        "push replaced the existing remote file"
    );
    let mut p = fixture("ipc_files_pull_params.json");
    let down = tmp.path().join("dog.jpg");
    p["local"] = json!(down.to_str().unwrap());
    let r = raw(&c, method::FILES_PULL, p).await.unwrap();
    assert_eq!(shape(&r), shape(&fixture("ipc_files_pull_result.json")));
    let pull_id = r["xfer_id"].as_u64().unwrap();
    let seq = follow(&mut notes, pull_id).await;
    let done = &seq.last().unwrap().params;
    assert_eq!(shape(done), shape(&fixture("ipc_transfer_done.json")));
    assert_eq!(done["dir"], "pull");
    assert_eq!(std::fs::read(&down).unwrap(), bytes(100_000, 2));

    // a failed transfer: device rejection → device code, fixture shape
    let mut p = fixture("ipc_files_pull_params.json");
    p["remote"] = json!("/nope.bin");
    p["local"] = json!(tmp.path().join("nope.bin").to_str().unwrap());
    let id = raw(&c, method::FILES_PULL, p).await.unwrap()["xfer_id"]
        .as_u64()
        .unwrap();
    let failed = follow(&mut notes, id).await.pop().unwrap().params;
    assert_eq!(shape(&failed), shape(&fixture("ipc_transfer_failed.json")));
    assert_eq!(failed["error"]["code"], 4);
    assert_eq!(failed["error"]["data"]["device_code"], 4);

    // transfers / cancel / clear_finished
    let r = raw(&c, method::FILES_TRANSFERS, json!({})).await.unwrap();
    assert_eq!(
        shape(&r)["transfers"][0],
        shape(&fixture("ipc_transfer_done.json"))
    );
    let ids: Vec<_> = r["transfers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["xfer_id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, vec![push_id, pull_id, id]);
    let mut p = fixture("ipc_files_cancel_params.json");
    p["xfer_id"] = json!(push_id);
    assert_eq!(
        raw(&c, method::FILES_CANCEL, p).await.unwrap(),
        empty,
        "finished: no-op"
    );
    assert_eq!(
        raw(&c, method::FILES_CLEAR_FINISHED, Value::Null)
            .await
            .unwrap(),
        empty
    );
    let r = raw(&c, method::FILES_TRANSFERS, Value::Null).await.unwrap();
    assert_eq!(r, json!({"transfers": []}));
    s.done().await;
}

#[tokio::test]
async fn errors_map_to_the_documented_codes() {
    let s = setup("errors", |_| {}).await;
    let c = s.client().await;
    let root = s.t.sim.root().to_path_buf();
    write_file(&root, "d/f.txt", b"x");
    let tmp = tempfile::tempdir().unwrap();
    let local = write_file(tmp.path(), "l.bin", b"local");
    let l = local.to_str().unwrap();
    let dev = fixture("ipc_files_error_device.json");
    let inv = fixture("ipc_files_error_invalid_params.json");
    let io = fixture("ipc_files_error_io.json");

    let check = |e: ErrorObject, code: i64, want: &Value| {
        assert_eq!(e.code, code, "{e:?}");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(shape(&v), shape(want), "{e:?}");
        e
    };
    // device errors: -32001 with the device's code
    for (m, p, dc) in [
        (method::FILES_LIST, json!({"path": "/missing"}), 4),
        (method::FILES_STAT, json!({"path": "/missing"}), 4),
        (method::FILES_LIST, json!({"path": "/d/f.txt"}), 2),
        (method::FILES_MKDIR, json!({"path": "/d/f.txt"}), 2),
        (method::FILES_DELETE, json!({"path": "/d"}), 5),
    ] {
        let e = check(
            raw(&c, m, p.clone()).await.unwrap_err(),
            code::DEVICE_ERROR,
            &dev,
        );
        assert_eq!(e.data.unwrap()["device_code"], dc, "{m} {p}");
    }
    // invalid params name the field
    for (m, p, key) in [
        (method::FILES_LIST, json!({"path": "rel"}), "path"),
        (
            method::FILES_LIST,
            json!({"path": "/", "limit": 0}),
            "limit",
        ),
        (method::FILES_STAT, json!({"path": "/a/../b"}), "path"),
        // the device's FAT rules are the host's too (fixtures/paths.json): refused before sending
        (method::FILES_STAT, json!({"path": "/a:b"}), "path"),
        (method::FILES_MKDIR, json!({"path": "/notes."}), "path"),
        (method::FILES_LIST, json!({"path": "/m80tmp"}), "path"),
        (
            method::FILES_PUSH,
            json!({"local": l, "remote": "/what?.txt"}),
            "remote",
        ),
        (
            method::FILES_DELETE,
            json!({"path": "/", "recursive": true}),
            "path",
        ),
        (
            method::FILES_PUSH,
            json!({"local": "rel.bin", "remote": "/x"}),
            "local",
        ),
        (
            method::FILES_PUSH,
            json!({"local": l, "remote": "/a//b"}),
            "remote",
        ),
        (
            method::FILES_PUSH,
            json!({"local": tmp.path(), "remote": "/x"}),
            "local",
        ),
        (
            method::FILES_PULL,
            json!({"remote": "/d/f.txt", "local": tmp.path()}),
            "local",
        ),
        (
            method::FILES_PULL,
            json!({"remote": "/", "local": l}),
            "remote",
        ),
        (method::FILES_CANCEL, json!({"xfer_id": 424242}), "xfer_id"),
    ] {
        let e = check(
            raw(&c, m, p.clone()).await.unwrap_err(),
            code::INVALID_PARAMS,
            &inv,
        );
        assert_eq!(e.data.unwrap()["key"], key, "{m} {p}");
    }
    // missing params are -32602 too (serde)
    let e = raw(&c, method::FILES_PUSH, json!({"local": l}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::INVALID_PARAMS);
    // local I/O
    let missing = tmp.path().join("missing.bin");
    let e = raw(
        &c,
        method::FILES_PUSH,
        json!({"local": missing, "remote": "/x"}),
    )
    .await
    .unwrap_err();
    check(e, code::IO_ERROR, &io);
    let e = raw(
        &c,
        method::FILES_PULL,
        json!({"remote": "/d/f.txt", "local": tmp.path().join("no/dir/x")}),
    )
    .await
    .unwrap_err();
    check(e, code::IO_ERROR, &io);
    // not linked
    s.t.sim.set_online(false);
    let mut rx = s.t.h.watch_link();
    timeout(
        Duration::from_secs(30),
        rx.wait_for(|st| st.linked().is_none()),
    )
    .await
    .unwrap()
    .unwrap();
    let e = raw(&c, method::FILES_LIST, json!({"path": "/"}))
        .await
        .unwrap_err();
    check(
        e,
        code::NOT_LINKED,
        &fixture("ipc_files_error_not_linked.json"),
    );
    let e = raw(&c, method::FILES_PUSH, json!({"local": l, "remote": "/x"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::NOT_LINKED);
    s.done().await;
}

#[tokio::test]
async fn device_without_files_capability_is_unsupported() {
    let s = setup("caps", |c| c.caps = vec!["stats".into()]).await;
    let c = s.client().await;
    let e = raw(&c, method::FILES_LIST, json!({"path": "/"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::UNSUPPORTED);
    assert_eq!(
        shape(&serde_json::to_value(&e).unwrap()),
        shape(&fixture("ipc_files_error_unsupported.json"))
    );
    s.done().await;
}

#[tokio::test]
async fn xfer_ids_correlate_results_and_notifications_across_clients() {
    let s = setup("xfer", |_| {}).await;
    let mut watcher = s.client().await;
    let mut notes = watcher.take_notifications().unwrap();
    watcher.subscribe(&[Topic::Transfers]).await.unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut expected = vec![];
    let clients = [s.client().await, s.client().await];
    for i in 0..6usize {
        let c = &clients[i % 2];
        let local = write_file(
            tmp.path(),
            &format!("f{i}.bin"),
            &bytes(20_000 + i * 1000, i as u32),
        );
        let remote = format!("/x/f{i}.bin");
        let r: FilesPushResult = c
            .call(
                method::FILES_PUSH,
                &FilesPushParams {
                    local: local.to_str().unwrap().into(),
                    remote: remote.clone(),
                },
            )
            .await
            .unwrap();
        expected.push((r.xfer_id, local, remote, 20_000 + i as u64 * 1000));
    }
    let ids: BTreeSet<_> = expected.iter().map(|e| e.0).collect();
    assert_eq!(ids.len(), 6, "unique ids");
    for (id, local, remote, size) in &expected {
        let seq = follow(&mut notes, *id).await;
        for n in &seq {
            let t: Transfer = serde_json::from_value(n.params.clone()).unwrap();
            assert_eq!(&t.local, local.to_str().unwrap());
            assert_eq!(&t.remote, remote);
        }
        let last: Transfer = serde_json::from_value(seq.last().unwrap().params.clone()).unwrap();
        assert_eq!(
            (last.state, last.bytes, last.total),
            (XferState::Done, *size, *size)
        );
        assert_eq!(
            std::fs::read(s.t.sim.root().join(&remote[1..])).unwrap(),
            std::fs::read(local).unwrap()
        );
    }
    let l: TransfersList = clients[0]
        .call(method::FILES_TRANSFERS, &Empty {})
        .await
        .unwrap();
    let listed: Vec<_> = l.transfers.iter().map(|t| t.xfer_id).collect();
    assert_eq!(listed, ids.into_iter().collect::<Vec<_>>());
    s.done().await;
}
