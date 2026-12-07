//! `files.*` in-process against m80-sim (paused time): list paging, pull round trips (incl.
//! multi-megabyte and resume after a reconnect), cancellation without leftovers, queue order,
//! the notification sequence, `files.clear_finished`, a missing SD card.

mod common;

use std::path::Path;
use std::time::Duration;

use common::*;
use m80_ipc::api::files::{Transfer, XferDir, XferState};
use m80_ipc::rpc::code;
use m80_proto::chan::files::method as fm;
use m80_proto::chan::FILES;
use m80_sim::Faults;
use m80d::features::files::FilesFeature;
use m80d::ServiceError;
use tokio::sync::broadcast;

fn files(t: &Harness) -> &FilesFeature {
    t.h.feature_ref::<FilesFeature>()
}

async fn wait(t: &Harness, id: u64) -> Transfer {
    tokio::time::timeout(Duration::from_secs(900), files(t).wait(id))
        .await
        .expect("transfer did not finish")
        .expect("transfer unknown")
}

fn pull(t: &Harness, remote: &str, local: &Path) -> u64 {
    files(t)
        .pull(&t.h, remote, local.to_str().unwrap())
        .unwrap()
        .xfer_id
}

fn push(t: &Harness, local: &Path, remote: &str) -> u64 {
    files(t)
        .push(&t.h, local.to_str().unwrap(), remote)
        .unwrap()
        .xfer_id
}

/// Every entry of a local directory (to find temporary files).
fn dir_names(p: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(p)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn drain(rx: &mut broadcast::Receiver<Transfer>) -> Vec<Transfer> {
    let mut v = vec![];
    while let Ok(t) = rx.try_recv() {
        v.push(t);
    }
    v
}

#[tokio::test(start_paused = true)]
async fn list_follows_device_paging_and_honours_limit() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.update(|s| s.sd.list_page = 7);
    for i in 0..50 {
        write_file(t.sim.root(), &format!("many/f{i:03}.txt"), &bytes(i, 1));
    }
    std::fs::create_dir_all(t.sim.root().join("many/sub")).unwrap();
    let before = t.sim.with(|s| s.count(FILES, fm::LIST));
    let l = files(&t).list(&t.h, "/many", None).await.unwrap();
    assert!(!l.truncated);
    assert_eq!(l.entries.len(), 51);
    let names: Vec<_> = l.entries.iter().map(|e| e.name.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "device order (by name), no duplicates");
    sorted.dedup();
    assert_eq!(sorted.len(), 51);
    let f7 = l.entries.iter().find(|e| e.name == "f007.txt").unwrap();
    assert_eq!((f7.size, f7.dir), (7, false));
    assert!(
        f7.mtime.is_some_and(|t| t > 1_600_000_000),
        "LIST carries mtime: {f7:?}"
    );
    assert!(l.entries.iter().any(|e| e.name == "sub" && e.dir));
    // 51 entries at 7 per page = 8 LIST requests
    assert_eq!(t.sim.with(|s| s.count(FILES, fm::LIST)) - before, 8);

    let l = files(&t).list(&t.h, "/many", Some(10)).await.unwrap();
    assert!(l.truncated);
    assert_eq!(l.entries.len(), 10);
    assert_eq!(l.entries[9].name, "f009.txt");
    // exactly at a page boundary
    let l = files(&t).list(&t.h, "/many", Some(14)).await.unwrap();
    assert!(l.truncated);
    assert_eq!(l.entries.len(), 14);
    let l = files(&t).list(&t.h, "/many", Some(51)).await.unwrap();
    assert!(!l.truncated, "exactly all entries");
    for bad in [0, 100_001] {
        let e = files(&t).list(&t.h, "/many", Some(bad)).await.unwrap_err();
        assert_eq!(e.key, Some("limit"));
    }
    let e = files(&t).list(&t.h, "/nope", None).await.unwrap_err();
    assert!(matches!(e.error, ServiceError::Device { .. }), "{e:?}");
    assert_eq!(e.to_rpc().data.unwrap()["device_code"], 4);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn stat_mkdir_delete() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let f = files(&t);
    f.mkdir(&t.h, "/a/b/c").await.unwrap();
    f.mkdir(&t.h, "/a/b/c").await.unwrap(); // exists: fine
    write_file(t.sim.root(), "a/b/c/x.bin", &bytes(1234, 2));
    let st = f.stat(&t.h, "/a/b/c/x.bin").await.unwrap();
    assert_eq!((st.size, st.dir), (1234, false));
    assert!(
        st.mtime.is_some_and(|t| t > 1_600_000_000),
        "Unix seconds: {:?}",
        st.mtime
    );
    // the device's mtime 0 ("no timestamp") is absent over IPC, in STAT and in LIST
    let undated = t.sim.root().join("a/b/c/x.bin");
    std::fs::File::options()
        .write(true)
        .open(&undated)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let st = f.stat(&t.h, "/a/b/c/x.bin").await.unwrap();
    assert_eq!(st.mtime, None);
    assert!(!serde_json::to_value(st)
        .unwrap()
        .as_object()
        .unwrap()
        .contains_key("mtime"));
    let l = f.list(&t.h, "/a/b/c", None).await.unwrap();
    assert_eq!(
        (l.entries[0].name.as_str(), l.entries[0].mtime),
        ("x.bin", None)
    );
    let l = f.list(&t.h, "/", None).await.unwrap();
    assert!(
        l.entries
            .iter()
            .all(|e| e.mtime.is_some_and(|t| t > 1_600_000_000)),
        "{l:?}"
    );
    assert!(f.stat(&t.h, "/a/b").await.unwrap().dir);
    // a file in the way of mkdir → device ERR 2
    let e = f.mkdir(&t.h, "/a/b/c/x.bin").await.unwrap_err();
    assert_eq!(e.to_rpc().data.unwrap()["device_code"], 2);
    // non-empty directory without recursive → device error (sim: 5 denied)
    let e = f.delete(&t.h, "/a", false).await.unwrap_err();
    assert_eq!(e.to_rpc().code, code::DEVICE_ERROR);
    assert_eq!(e.to_rpc().data.unwrap()["device_code"], 5);
    f.delete(&t.h, "/a/b/c/x.bin", false).await.unwrap();
    f.delete(&t.h, "/a", true).await.unwrap();
    assert!(!t.sim.root().join("a").exists());
    let e = f.stat(&t.h, "/a").await.unwrap_err();
    assert_eq!(e.to_rpc().data.unwrap()["device_code"], 4);
    let e = f.delete(&t.h, "/", true).await.unwrap_err();
    assert_eq!(
        (e.key, e.to_rpc().code),
        (Some("path"), code::INVALID_PARAMS)
    );
    let e = f.stat(&t.h, "a/../b").await.unwrap_err();
    assert_eq!(e.key, Some("path"));
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn pull_round_trip_multi_megabyte() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let data = bytes(3 * 1024 * 1024 + 4321, 3);
    write_file(t.sim.root(), "big/blob.bin", &data);
    write_file(t.sim.root(), "small.txt", b"hello");
    write_file(t.sim.root(), "empty", b"");
    let dst = tempfile::tempdir().unwrap();
    let local = dst.path().join("blob.bin");
    let mut notes = t.h.subscribe_transfers();
    // 1 ms per device frame (~800 READs), so progress is reported along the way
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(1),
        ..Faults::default()
    });
    let id = pull(&t, "/big/blob.bin", &local);
    let r = wait(&t, id).await;
    t.sim.set_faults(Faults::default());
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(r.dir, XferDir::Pull);
    assert_eq!((r.bytes, r.total), (data.len() as u64, data.len() as u64));
    assert_eq!(std::fs::read(&local).unwrap(), data, "byte-identical");
    assert_eq!(dir_names(dst.path()), vec!["blob.bin"], "no temp file left");
    let seen = drain(&mut notes);
    assert_eq!(seen.first().unwrap().state, XferState::Queued);
    assert_eq!(seen.first().unwrap().total, 0, "size unknown until started");
    // the size is announced as soon as STAT returns it, before any data
    assert_eq!(
        (seen[2].state, seen[2].bytes, seen[2].total),
        (XferState::Running, 0, data.len() as u64)
    );
    assert!(seen.iter().any(|n| n.state == XferState::Running
        && n.total == data.len() as u64
        && n.bytes > 0
        && n.bytes < n.total));

    // an existing local file is replaced; empty files work
    let existing = write_file(dst.path(), "small.txt", b"old content, longer");
    assert_eq!(
        wait(&t, pull(&t, "/small.txt", &existing)).await.state,
        XferState::Done
    );
    assert_eq!(std::fs::read(&existing).unwrap(), b"hello");
    let e = dst.path().join("empty");
    assert_eq!(
        wait(&t, pull(&t, "/empty", &e)).await.state,
        XferState::Done
    );
    assert_eq!(std::fs::read(&e).unwrap(), b"");

    // device errors fail the transfer with the device code; nothing is created locally
    let r = wait(&t, pull(&t, "/missing.bin", &dst.path().join("m.bin"))).await;
    assert_eq!(r.state, XferState::Failed);
    assert_eq!(r.error.unwrap().code, 4);
    let r = wait(&t, pull(&t, "/big", &dst.path().join("dir.bin"))).await;
    assert_eq!(r.state, XferState::Failed);
    assert_eq!(r.error.unwrap().code, code::INVALID_PARAMS, "a directory");
    assert_eq!(
        dir_names(dst.path()),
        vec!["blob.bin", "empty", "small.txt"]
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn pull_resumes_after_a_reconnect() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let data = bytes(600_000, 4);
    write_file(t.sim.root(), "r.bin", &data);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    let dst = tempfile::tempdir().unwrap();
    let local = dst.path().join("r.bin");
    let id = pull(&t, "/r.bin", &local);
    t.sim_until("download under way", |s| s.count(FILES, fm::READ) >= 30)
        .await;
    t.sim.drop_connection();
    t.sim.set_faults(Faults::default());
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(&local).unwrap(), data);
    let reads = t.sim.with(|s| s.count(FILES, fm::READ));
    assert!(
        reads < 600_000 / 4000 + 30,
        "continued, not restarted: {reads}"
    );
    assert_eq!(dir_names(dst.path()), vec!["r.bin"]);

    // the remote file changes while the link is down: the download starts over
    let id = pull(&t, "/r.bin", &local);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    let n0 = t.sim.with(|s| s.count(FILES, fm::READ));
    t.sim_until("second download under way", |s| {
        s.count(FILES, fm::READ) >= n0 + 30
    })
    .await;
    let data2 = bytes(500_000, 5);
    t.sim.restart_for(Duration::from_secs(1));
    write_file(t.sim.root(), "r.bin", &data2);
    t.sim.set_faults(Faults::default());
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(&local).unwrap(), data2);
    assert_eq!(dir_names(dst.path()), vec!["r.bin"]);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn pull_validates_the_local_destination() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    write_file(t.sim.root(), "x", b"x");
    let dst = tempfile::tempdir().unwrap();
    let f =
        |remote: &str, local: &str| files(&t).pull(&t.h, remote, local).map(|_| ()).unwrap_err();
    let e = f("/x", "relative/x");
    assert_eq!(e.key, Some("local"));
    let e = f("/x", dst.path().to_str().unwrap());
    assert_eq!(e.key, Some("local"), "no overwriting a directory");
    assert_eq!(e.to_rpc().code, code::INVALID_PARAMS);
    let e = f("/x", dst.path().join("no/such/dir/x").to_str().unwrap());
    assert_eq!(e.to_rpc().code, code::IO_ERROR, "missing parent: {e:?}");
    let e = f("/../x", dst.path().join("x").to_str().unwrap());
    assert_eq!(e.key, Some("remote"));
    let e = f("/", dst.path().join("x").to_str().unwrap());
    assert_eq!(e.key, Some("remote"));
    assert!(files(&t).transfers().transfers.is_empty());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn cancel_mid_transfer_leaves_no_temp_files() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(500_000, 6);
    let local = write_file(src.path(), "up.bin", &data);
    write_file(t.sim.root(), "down.bin", &data);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });

    // push: the device's staged upload is gone too
    let id = push(&t, &local, "/up.bin");
    t.sim_until("upload under way", |s| {
        s.count(FILES, fm::WRITE_CHUNK) >= 10
    })
    .await;
    assert_eq!(t.sim.with(|s| s.sd.staged_files()), 1);
    files(&t).cancel(id).unwrap();
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Cancelled);
    assert!(r.bytes > 0 && r.bytes < r.total, "{r:?}");
    assert!(r.error.is_none());
    t.sim.with(|s| {
        assert_eq!(s.sd.open_xfers(), 0);
        assert_eq!(s.sd.staged_files(), 0, "no temp file on the device");
    });
    assert!(!t.sim.root().join("up.bin").exists());
    assert_eq!(
        dir_names(src.path()),
        vec!["up.bin"],
        "local file untouched"
    );

    // pull: the local temporary file is removed and an existing file is left as it was
    let dst = tempfile::tempdir().unwrap();
    let target = write_file(dst.path(), "down.bin", b"previous");
    let id = pull(&t, "/down.bin", &target);
    let n0 = t.sim.with(|s| s.count(FILES, fm::READ));
    t.sim_until("download under way", |s| {
        s.count(FILES, fm::READ) >= n0 + 10
    })
    .await;
    assert_eq!(dir_names(dst.path()).len(), 2, "temp file while running");
    files(&t).cancel(id).unwrap();
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Cancelled);
    assert_eq!(dir_names(dst.path()), vec!["down.bin"], "no temp file");
    assert_eq!(std::fs::read(&target).unwrap(), b"previous");

    // cancelling again / a finished transfer is a no-op; unknown ids are a param error
    files(&t).cancel(id).unwrap();
    assert_eq!(
        files(&t).queue().get(id).unwrap().state,
        XferState::Cancelled
    );
    let e = files(&t).cancel(9999).unwrap_err();
    assert_eq!(e.key, Some("xfer_id"));
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn queue_runs_one_transfer_at_a_time_in_order() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(2),
        ..Faults::default()
    });
    let src = tempfile::tempdir().unwrap();
    let a = write_file(src.path(), "a.bin", &bytes(80_000, 1));
    let c = write_file(src.path(), "c.bin", &bytes(30_000, 3));
    write_file(t.sim.root(), "b.bin", &bytes(50_000, 2));
    let dst = tempfile::tempdir().unwrap();
    let mut notes = t.h.subscribe_transfers();
    let ia = push(&t, &a, "/q/a.bin");
    let ib = pull(&t, "/b.bin", &dst.path().join("b.bin"));
    let ic = push(&t, &c, "/q/c.bin");
    let id_cancelled = push(&t, &c, "/q/never.bin");
    assert!(ia < ib && ib < ic && ic < id_cancelled, "ids increase");
    // a queued transfer cancelled before its turn never touches the device
    files(&t).cancel(id_cancelled).unwrap();
    let listed: Vec<_> = files(&t)
        .transfers()
        .transfers
        .iter()
        .map(|t| t.xfer_id)
        .collect();
    assert_eq!(listed, vec![ia, ib, ic, id_cancelled]);
    for id in [ia, ib, ic] {
        assert_eq!(wait(&t, id).await.state, XferState::Done);
    }
    let seen = drain(&mut notes);
    // at most one running at a time, starts in submission order
    let mut running: Option<u64> = None;
    let mut started = vec![];
    for n in &seen {
        match n.state {
            XferState::Running => {
                if running != Some(n.xfer_id) {
                    assert_eq!(running, None, "two transfers running: {n:?}");
                    running = Some(n.xfer_id);
                    started.push(n.xfer_id);
                }
            }
            s if s.is_finished() && running == Some(n.xfer_id) => {
                running = None;
            }
            _ => {}
        }
    }
    assert_eq!(started, vec![ia, ib, ic]);
    let cancelled: Vec<_> = seen.iter().filter(|n| n.xfer_id == id_cancelled).collect();
    assert_eq!(
        cancelled.iter().map(|n| n.state).collect::<Vec<_>>(),
        vec![XferState::Queued, XferState::Cancelled]
    );
    assert!(!t.sim.root().join("q/never.bin").exists());
    assert_eq!(t.sim.with(|s| s.count(FILES, fm::WRITE_BEGIN)), 2);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn notification_sequence_of_one_push() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(5),
        ..Faults::default()
    });
    let src = tempfile::tempdir().unwrap();
    let data = bytes(400_000, 7);
    let local = write_file(src.path(), "n.bin", &data);
    let mut notes = t.h.subscribe_transfers();
    let id = push(&t, &local, "/n.bin");
    let mut seq = vec![];
    loop {
        let n = tokio::time::timeout(Duration::from_secs(60), notes.recv())
            .await
            .unwrap()
            .unwrap();
        let at = tokio::time::Instant::now();
        let end = n.state.is_finished();
        seq.push((at, n));
        if end {
            break;
        }
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        drain(&mut notes).is_empty(),
        "nothing after the terminal state"
    );
    let states: Vec<_> = seq.iter().map(|(_, n)| n.state).collect();
    assert_eq!(states[0], XferState::Queued);
    assert_eq!(*states.last().unwrap(), XferState::Done);
    assert!(states[1..states.len() - 1]
        .iter()
        .all(|s| *s == XferState::Running));
    assert!(seq.iter().all(|(_, n)| n.xfer_id == id
        && n.dir == XferDir::Push
        && n.local == local.to_str().unwrap()
        && n.remote == "/n.bin"
        && n.error.is_none()));
    assert_eq!(seq[1].1.bytes, 0, "running starts at 0");
    let bytes: Vec<u64> = seq.iter().map(|(_, n)| n.bytes).collect();
    assert!(bytes.windows(2).all(|w| w[0] <= w[1]), "{bytes:?}");
    let total = data.len() as u64;
    assert!(seq[2..].iter().all(|(_, n)| n.total == total));
    // all bytes acknowledged is reported while still running, then done
    let n = seq.len();
    assert_eq!(
        (seq[n - 2].1.state, seq[n - 2].1.bytes),
        (XferState::Running, total)
    );
    assert_eq!(seq[n - 1].1.bytes, total);
    // progress throttled: intermediate updates at least 100 ms apart
    let progress: Vec<_> = seq[2..n - 2].iter().map(|(at, _)| *at).collect();
    assert!(
        progress.len() >= 3,
        "{} progress notifications",
        progress.len()
    );
    assert!(progress
        .windows(2)
        .all(|w| w[1].duration_since(w[0]) >= Duration::from_millis(100)));
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn clear_finished_keeps_active_transfers() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let small = write_file(src.path(), "s.bin", &bytes(1000, 1));
    let done = push(&t, &small, "/s.bin");
    assert_eq!(wait(&t, done).await.state, XferState::Done);
    let failed = pull(&t, "/missing", &src.path().join("m"));
    assert_eq!(wait(&t, failed).await.state, XferState::Failed);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    let big = write_file(src.path(), "b.bin", &bytes(500_000, 2));
    let running = push(&t, &big, "/b.bin");
    let queued = push(&t, &small, "/s2.bin");
    t.sim_until("upload under way", |s| s.count(FILES, fm::WRITE_CHUNK) >= 5)
        .await;
    assert_eq!(files(&t).transfers().transfers.len(), 4);
    files(&t).clear_finished();
    let left: Vec<_> = files(&t)
        .transfers()
        .transfers
        .iter()
        .map(|t| (t.xfer_id, t.state))
        .collect();
    assert_eq!(
        left,
        vec![(running, XferState::Running), (queued, XferState::Queued)]
    );
    assert_eq!(files(&t).cancel(done).unwrap_err().key, Some("xfer_id"));
    t.sim.set_faults(Faults::default());
    assert_eq!(wait(&t, queued).await.state, XferState::Done);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn finished_transfers_are_kept_up_to_a_limit() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let small = write_file(src.path(), "s.bin", b"s");
    let mut last = 0;
    for i in 0..40 {
        last = push(&t, &small, &format!("/k{i}"));
    }
    wait(&t, last).await;
    let l = files(&t).transfers().transfers;
    assert_eq!(l.len(), m80d::features::files::queue::KEEP_FINISHED);
    assert_eq!(l.last().unwrap().xfer_id, last);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn missing_sd_card_is_device_err_4_everywhere() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    write_file(t.sim.root(), "x", b"x");
    t.sim.update(|s| s.sd.absent = true);
    let f = files(&t);
    let dc = |e: m80d::features::files::FilesError| {
        let o = e.to_rpc();
        assert_eq!(o.code, code::DEVICE_ERROR);
        o.data.unwrap()["device_code"].as_u64().unwrap()
    };
    assert_eq!(dc(f.list(&t.h, "/", None).await.unwrap_err()), 4);
    assert_eq!(dc(f.stat(&t.h, "/x").await.unwrap_err()), 4);
    assert_eq!(dc(f.mkdir(&t.h, "/d").await.unwrap_err()), 4);
    assert_eq!(dc(f.delete(&t.h, "/x", false).await.unwrap_err()), 4);
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "u.bin", b"upload");
    let r = wait(&t, push(&t, &local, "/u.bin")).await;
    assert_eq!((r.state, r.error.unwrap().code), (XferState::Failed, 4));
    let r = wait(&t, pull(&t, "/x", &src.path().join("x"))).await;
    assert_eq!((r.state, r.error.unwrap().code), (XferState::Failed, 4));
    assert_eq!(dir_names(src.path()), vec!["u.bin"]);
    t.sim.update(|s| s.sd.absent = false);
    assert!(f.stat(&t.h, "/x").await.is_ok());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn transfers_wait_for_the_device_then_fail_not_linked() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let big = write_file(src.path(), "a.bin", &bytes(400_000, 1));
    let small = write_file(src.path(), "b.bin", &bytes(10_000, 2));
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    // A runs, B waits its turn; the device goes away for good during A
    let a = push(&t, &big, "/a.bin");
    let b = push(&t, &small, "/b.bin");
    t.sim_until("upload under way", |s| s.count(FILES, fm::WRITE_CHUNK) >= 5)
        .await;
    t.sim.set_online(false);
    let ra = wait(&t, a).await;
    assert_eq!(ra.error.unwrap().code, code::LINK_LOST, "A had the link");
    // B starts without a device: it waits LINK_WAIT, showing `running`, then fails
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(files(&t).queue().get(b).unwrap().state, XferState::Running);
    let rb = wait(&t, b).await;
    assert_eq!(rb.state, XferState::Failed);
    assert_eq!(rb.error.unwrap().code, code::NOT_LINKED, "B never had it");
    // methods that need the device fail at once
    let e = files(&t)
        .push(&t.h, small.to_str().unwrap(), "/c.bin")
        .unwrap_err();
    assert_eq!(e.to_rpc().code, code::NOT_LINKED);
    let e = files(&t).list(&t.h, "/", None).await.unwrap_err();
    assert_eq!(e.to_rpc().code, code::NOT_LINKED);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn slow_device_methods_get_their_own_budget() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let f = files(&t);
    for i in 0..20 {
        write_file(
            t.sim.root(),
            &format!("big/d{}/f{i}.bin", i % 4),
            &bytes(100, 3),
        );
    }
    // a recursive DELETE the device works on for 40 s: longer than the link's default request budget
    // (2 s x 3), well within DELETE's; m80d keeps waiting (retries of the running request are ignored)
    let slow = |m, secs| (FILES, m, Duration::from_secs(secs));
    t.sim.set_faults(Faults {
        slow_requests: vec![slow(fm::DELETE, 40)],
        ..Faults::default()
    });
    let t0 = tokio::time::Instant::now();
    f.delete(&t.h, "/big", true).await.unwrap();
    assert!(
        t0.elapsed() >= Duration::from_secs(40),
        "{:?}",
        t0.elapsed()
    );
    assert!(!t.sim.root().join("big").exists());
    assert_eq!(
        t.sim.with(|s| s.count(FILES, fm::DELETE)),
        1,
        "handled once"
    );
    // past its budget it is a timeout (the device still finishes it)
    write_file(t.sim.root(), "again/x.bin", &bytes(10, 1));
    t.sim.set_faults(Faults {
        slow_requests: vec![slow(fm::DELETE, 200)],
        ..Faults::default()
    });
    let e = f.delete(&t.h, "/again", true).await.unwrap_err();
    assert_eq!(e.to_rpc().code, code::TIMEOUT, "{e:?}");
    // methods without a budget of their own keep the link's default: a 10 s STAT times out
    t.sim.set_faults(Faults {
        slow_requests: vec![slow(fm::STAT, 10)],
        ..Faults::default()
    });
    let e = f.stat(&t.h, "/").await.unwrap_err();
    assert_eq!(e.to_rpc().code, code::TIMEOUT, "{e:?}");
    // a push whose WRITE_BEGIN (free-space scan) and WRITE_END (rename) take 20 s each still succeeds
    t.sim.set_faults(Faults {
        slow_requests: vec![slow(fm::WRITE_BEGIN, 20), slow(fm::WRITE_END, 20)],
        ..Faults::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("a.bin");
    std::fs::write(&local, bytes(10_000, 7)).unwrap();
    let id = push(&t, &local, "/up/a.bin");
    let x = wait(&t, id).await;
    assert_eq!(x.state, XferState::Done, "{x:?}");
    assert_eq!(
        std::fs::read(t.sim.root().join("up/a.bin")).unwrap(),
        bytes(10_000, 7)
    );
    t.shutdown().await;
}
