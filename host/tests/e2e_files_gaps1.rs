//! files — the activity kind `transfer` (`docs/contracts/gaps1/README.md` "Row 4", "Activity kinds")
//! and the problems `files.no_card`, `files.card_full` (`docs/contracts/lifecycle/README.md`
//! "Problem ids", "Problem wording"): m80d against m80-sim, paused time, loading
//! `activity_kinds.json` and the lifecycle problem examples.
//!
//! * `transfer` entries for a done push, a done pull and a failed push; none for a cancelled
//!   transfer; nothing without the activity feature.
//! * `files.no_card` while the sim reports `sd_total` 0; `files.card_full` below max(16 MiB, 1 %)
//!   free, cleared only from max(32 MiB, 2 %); both cleared when the session ends.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use m80_ipc::api::activity::Entry;
use m80_ipc::api::files::{Transfer, XferState};
use m80_ipc::api::service::Problem;
use m80_proto::chan::files::method as fm;
use m80_proto::chan::FILES;
use m80_sim::Faults;
use m80d::features::activity::activity;
use m80d::features::files::FilesFeature;
use m80d::features::lifecycle::problems;
use m80d::{Extensions, WithoutFeatures};
use serde_json::{json, Value};
use tokio::time::timeout;

const S: fn(u64) -> Duration = Duration::from_secs;
const MIB: u64 = 1 << 20;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(rel: &str) -> Value {
    let p = repo().join(rel);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn files(t: &Harness) -> &FilesFeature {
    t.h.feature_ref::<FilesFeature>()
}

async fn wait(t: &Harness, id: u64) -> Transfer {
    timeout(S(900), files(t).wait(id))
        .await
        .expect("transfer did not finish")
        .expect("transfer unknown")
}

fn push(t: &Harness, local: &Path, remote: &str) -> u64 {
    files(t)
        .push(&t.h, local.to_str().unwrap(), remote)
        .unwrap()
        .xfer_id
}

fn pull(t: &Harness, remote: &str, local: &Path) -> u64 {
    files(t)
        .pull(&t.h, remote, local.to_str().unwrap())
        .unwrap()
        .xfer_id
}

/// The `transfer` entries, oldest first.
fn transfers(t: &Harness) -> Vec<Entry> {
    let mut v: Vec<Entry> = activity(&t.h)
        .unwrap()
        .recent(200)
        .into_iter()
        .filter(|e| e.kind == "transfer")
        .collect();
    v.reverse();
    v
}

/// An entry as JSON with `id` and `t_ms` (stamped by the log) and `data.xfer_id` checked and removed.
fn comparable(e: &Entry, xfer_id: u64) -> Value {
    let mut v = serde_json::to_value(e).unwrap();
    assert!(v["t_ms"].as_u64().unwrap() > 0);
    let o = v.as_object_mut().unwrap();
    o.remove("id");
    o.remove("t_ms");
    assert_eq!(v["data"]["xfer_id"], xfer_id);
    v["data"].as_object_mut().unwrap().remove("xfer_id");
    v
}

fn example(i: usize) -> Value {
    let mut v =
        read_json("docs/contracts/gaps1/fixtures/activity_kinds.json")["transfer"][i].clone();
    let o = v.as_object_mut().unwrap();
    o.remove("id");
    o.remove("t_ms");
    v["data"].as_object_mut().unwrap().remove("xfer_id");
    v
}

// ---------------------------------------------------------------------------------------------
// activity: kind `transfer`

#[tokio::test(start_paused = true)]
async fn transfer_entries_for_done_and_failed_transfers_none_for_cancelled() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(t.sim.root().join("wallpapers")).unwrap();

    // a done push: the fixture's first example, byte for byte (ids and times aside)
    let local = write_file(src.path(), "desk.jpg", &bytes(2_400_000, 3));
    let id = push(&t, &local, "/wallpapers/desk.jpg");
    assert_eq!(wait(&t, id).await.state, XferState::Done);
    let got = transfers(&t);
    assert_eq!(got.len(), 1);
    assert_eq!(comparable(&got[0], id), example(0));
    assert!(
        !serde_json::to_string(&got[0])
            .unwrap()
            .contains(src.path().to_str().unwrap()),
        "no local path"
    );

    // a done pull
    write_file(t.sim.root(), "notes/today.txt", b"twelve bytes");
    let dst = src.path().join("today.txt");
    let id = pull(&t, "/notes/today.txt", &dst);
    assert_eq!(wait(&t, id).await.state, XferState::Done);
    let got = transfers(&t);
    assert_eq!(got.len(), 2);
    assert_eq!(
        comparable(&got[1], id),
        json!({"kind": "transfer", "title": "Received today.txt from the keyboard",
               "detail": "12 B from /notes",
               "data": {"dir": "pull", "remote": "/notes/today.txt", "bytes": 12, "state": "done"}})
    );

    // a failed push: the card has no room (the device's own message is the detail)
    t.sim
        .update(|s| s.sd.total_bytes = s.sd.used_bytes() + 1000);
    let big = write_file(src.path(), "big.bin", &bytes(50_000, 4));
    let id = push(&t, &big, "/big.bin");
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Failed);
    let err = r.error.unwrap();
    let device_msg = err.data.as_ref().unwrap()["device_msg"]
        .as_str()
        .unwrap()
        .to_owned();
    let got = transfers(&t);
    assert_eq!(got.len(), 3);
    let mut want = example(1);
    want["detail"] = json!(device_msg);
    assert_eq!(
        comparable(&got[2], id),
        want,
        "the fixture's failed push, the sim's message"
    );
    assert_eq!(got[2].data.as_ref().unwrap()["error_code"], err.code);

    // a cancelled push: no entry
    t.sim.update(|s| s.sd.total_bytes = 8 << 30);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    let up = write_file(src.path(), "up.bin", &bytes(500_000, 6));
    let id = push(&t, &up, "/up.bin");
    t.sim_until("upload under way", |s| {
        s.count(FILES, fm::WRITE_CHUNK) >= 10
    })
    .await;
    files(&t).cancel(id).unwrap();
    assert_eq!(wait(&t, id).await.state, XferState::Cancelled);
    // a queued transfer cancelled before its turn: none either
    let id = push(&t, &up, "/up2.bin");
    files(&t).cancel(id).unwrap();
    assert_eq!(wait(&t, id).await.state, XferState::Cancelled);
    assert_eq!(transfers(&t).len(), 3, "nothing for cancelled transfers");
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn without_the_activity_feature_transfers_work_and_nothing_is_recorded() {
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["activity"]));
    let t = start_ext(|_| {}, |_| {}, ext);
    t.linked(1).await;
    assert!(activity(&t.h).is_none());
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "a.bin", &bytes(10_000, 1));
    let id = push(&t, &local, "/a.bin");
    assert_eq!(wait(&t, id).await.state, XferState::Done);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// problems: files.no_card, files.card_full

fn ours(t: &Harness) -> Vec<Problem> {
    problems(&t.h)
        .list()
        .into_iter()
        .filter(|p| p.feature == "files")
        .collect()
}

/// Waits (bounded) until the files problems satisfy `pred` (the keepalive's INFO is checked every
/// 2 s, so a change on the card shows within a keepalive period and a check).
async fn until(t: &Harness, what: &str, pred: impl Fn(&[Problem]) -> bool) -> Vec<Problem> {
    let reg = problems(&t.h);
    let mut rx = reg.watch();
    timeout(S(120), async {
        loop {
            let now = ours(t);
            if pred(&now) {
                return now;
            }
            let _ = timeout(S(1), rx.changed()).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for: {what} (problems: {:?})", ours(t)))
}

fn ids(ps: &[Problem]) -> Vec<&str> {
    ps.iter().map(|p| p.id.as_str()).collect()
}

/// `p` as the lifecycle fixture's example of its id, `since_ms` aside and the detail given.
fn check_example(p: &Problem, detail: &str) {
    let mut want =
        read_json("docs/contracts/lifecycle/fixtures/problems_examples.json")[&p.id].clone();
    want["detail"] = json!(detail);
    let mut got = serde_json::to_value(p).unwrap();
    assert!(got["since_ms"].as_u64().unwrap() > 0);
    got["since_ms"] = want["since_ms"].clone();
    assert_eq!(got, want);
}

async fn unlink(t: &Harness) {
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(S(600), rx.wait_for(|s| s.linked().is_none()))
        .await
        .expect("link down")
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn no_card_while_the_device_reports_sd_total_0() {
    let t = start(|sc| sc.sd_total = 0, |_| {});
    t.linked(1).await;
    let ps = until(&t, "files.no_card", |p| ids(p) == ["files.no_card"]).await;
    check_example(
        &ps[0],
        read_json("docs/contracts/lifecycle/fixtures/problems_examples.json")["files.no_card"]
            ["detail"]
            .as_str()
            .unwrap(),
    );
    // a card appears: cleared by the next INFO
    t.sim.update(|s| s.sd.total_bytes = 8 << 30);
    until(&t, "cleared", |p| p.is_empty()).await;
    // gone again, then the session ends: cleared
    t.sim.update(|s| s.sd.total_bytes = 0);
    until(&t, "files.no_card again", |p| ids(p) == ["files.no_card"]).await;
    unlink(&t).await;
    until(&t, "cleared at unlink", |p| p.is_empty()).await;
    // and stays cleared while not linked
    tokio::time::sleep(S(30)).await;
    assert!(ours(&t).is_empty());
    // the next session sets it again
    t.sim.set_online(true);
    t.linked(2).await;
    until(&t, "files.no_card in the next session", |p| {
        ids(p) == ["files.no_card"]
    })
    .await;
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn card_full_below_16_mib_cleared_only_from_32_mib() {
    // an empty card of 10 MiB: 10 MiB free < max(16 MiB, 1 %)
    let t = start(|sc| sc.sd_total = 10 * MIB, |_| {});
    t.linked(1).await;
    let ps = until(&t, "files.card_full", |p| ids(p) == ["files.card_full"]).await;
    check_example(
        &ps[0],
        "10.5 MB free of 10.5 MB. Delete files you no longer need.",
    );
    // 21 MiB free: still below 32 MiB, still set (with the new sizes)
    t.sim.update(|s| s.sd.total_bytes = 20 * MIB);
    let ps = until(&t, "the new detail", |p| {
        p.len() == 1 && p[0].detail.starts_with("21.0 MB free of 21.0 MB")
    })
    .await;
    assert_eq!(ps[0].id, "files.card_full");
    // 40 MiB free: cleared
    t.sim.update(|s| s.sd.total_bytes = 40 * MIB);
    until(&t, "cleared from 32 MiB", |p| p.is_empty()).await;
    // 20 MiB free is not below 16 MiB: not set again
    t.sim.update(|s| s.sd.total_bytes = 20 * MIB);
    tokio::time::sleep(S(30)).await;
    assert!(ours(&t).is_empty(), "between the two limits: unchanged");
    // below 16 MiB again, then the session ends
    t.sim.update(|s| s.sd.total_bytes = 15 * MIB);
    until(&t, "set again", |p| ids(p) == ["files.card_full"]).await;
    unlink(&t).await;
    until(&t, "cleared at unlink", |p| p.is_empty()).await;
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_card_with_room_reports_nothing() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    tokio::time::sleep(S(30)).await;
    assert!(ours(&t).is_empty(), "{:?}", ours(&t));
    // what a file written to the card does to the free space is seen by the next INFO
    t.sim
        .update(|s| s.sd.total_bytes = s.sd.used_bytes() + 20 * MIB);
    tokio::time::sleep(S(30)).await;
    assert!(ours(&t).is_empty());
    write_file(t.sim.root(), "fill.bin", &vec![0u8; 5 * MIB as usize]);
    until(&t, "almost full after a write", |p| {
        ids(p) == ["files.card_full"]
    })
    .await;
    t.shutdown().await;
}
