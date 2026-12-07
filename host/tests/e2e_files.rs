//! `files.push` end-to-end against m80-sim: chunking, SHA-256 verification on the device, hash
//! mismatch as a failed transfer, lossy links, recovery from wrong offsets (device `next` in the
//! ERR 2 payload, or the last acknowledged one), device restart / reconnect mid-push (resume or
//! restart), link down for good, parameter validation.

mod common;

use std::path::Path;
use std::time::Duration;

use common::*;
use m80_ipc::api::files::{Transfer, XferState};
use m80_ipc::rpc::code;
use m80_proto::chan::files::{method as fm, WriteChunk};
use m80_proto::chan::FILES;
use m80_proto::msg::Bytes;
use m80_sim::Faults;
use m80d::features::files::FilesFeature;
use m80d::ServiceError;

fn files(t: &Harness) -> &FilesFeature {
    t.h.feature_ref::<FilesFeature>()
}

/// Queues a push and waits for its end.
async fn push(t: &Harness, local: &Path, remote: &str) -> Transfer {
    let id = files(t)
        .push(&t.h, local.to_str().unwrap(), remote)
        .unwrap()
        .xfer_id;
    wait(t, id).await
}

async fn wait(t: &Harness, id: u64) -> Transfer {
    tokio::time::timeout(Duration::from_secs(900), files(t).wait(id))
        .await
        .expect("transfer did not finish")
        .expect("transfer unknown")
}

fn chunks(t: &Harness) -> u64 {
    t.sim.with(|s| s.count(FILES, fm::WRITE_CHUNK))
}

fn begins(t: &Harness) -> u64 {
    t.sim.with(|s| s.count(FILES, fm::WRITE_BEGIN))
}

fn no_device_leftovers(t: &Harness) {
    t.sim.with(|s| {
        assert_eq!(s.sd.open_xfers(), 0, "device transfer still open");
        assert_eq!(s.sd.staged_files(), 0, "device temp file left");
    });
}

#[tokio::test(start_paused = true)]
async fn push_end_to_end_with_progress() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(100_000, 1);
    let local = write_file(src.path(), "a.bin", &data);
    let mut progress = t.h.subscribe_transfers();

    let r = push(&t, &local, "/wallpapers/new/a.bin").await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!((r.bytes, r.total), (100_000, 100_000));
    assert_eq!(r.remote, "/wallpapers/new/a.bin");
    assert_eq!(r.local, local.to_str().unwrap());
    let on_card = std::fs::read(t.sim.root().join("wallpapers/new/a.bin")).unwrap();
    assert_eq!(on_card, data, "byte-identical on the simulated SD card");

    // 100 000 bytes at the default 3840-byte chunk = 27 chunks.
    t.sim.with(|s| {
        assert_eq!(s.count(2, fm::WRITE_BEGIN), 1);
        assert_eq!(s.count(2, fm::WRITE_CHUNK), 27);
        assert_eq!(s.count(2, fm::WRITE_END), 1);
        assert!(s.count(2, fm::MKDIR) >= 2, "parents created");
    });
    no_device_leftovers(&t);
    let mut last = None;
    while let Ok(p) = progress.try_recv() {
        assert_eq!(p.xfer_id, r.xfer_id);
        last = Some(p);
    }
    let last = last.expect("progress notifications");
    assert_eq!(
        (last.state, last.bytes, last.total),
        (XferState::Done, 100_000, 100_000)
    );

    // pushing onto an existing remote path replaces it
    let data2 = bytes(5_000, 11);
    let local2 = write_file(src.path(), "b.bin", &data2);
    assert_eq!(
        push(&t, &local2, "/wallpapers/new/a.bin").await.state,
        XferState::Done
    );
    assert_eq!(
        std::fs::read(t.sim.root().join("wallpapers/new/a.bin")).unwrap(),
        data2
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_resumes_after_rejected_chunks_without_next() {
    // A device predating the v1 clarification answers ERR 2 without `next`: the host resumes from
    // the last `next` it received.
    let t = start(|c| c.seed = 99, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(40_000, 5);
    let local = write_file(src.path(), "r.bin", &data);
    t.sim.set_faults(Faults {
        reject_chunk_rate: 0.3,
        ..Faults::default()
    });
    let r = push(&t, &local, "/r.bin").await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(t.sim.root().join("r.bin")).unwrap(), data);
    assert!(
        chunks(&t) > 40_000 / 3840 + 1,
        "some chunks were rejected and re-sent: {}",
        chunks(&t)
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_follows_the_device_next_after_a_wrong_offset() {
    // The device gets ahead of the host (as if it had written chunks whose responses were lost):
    // the host's next chunk is at a wrong offset, the device answers ERR 2 with `next`, and the
    // host continues from there. Re-sending from its own offset would be refused forever.
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(200_000, 6);
    let local = write_file(src.path(), "w.bin", &data);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(5),
        ..Faults::default()
    });
    let id = files(&t)
        .push(&t.h, local.to_str().unwrap(), "/w.bin")
        .unwrap()
        .xfer_id;
    t.sim_until("upload under way", |s| s.count(FILES, fm::WRITE_CHUNK) >= 5)
        .await;
    let jumped = t.sim.update(|s| {
        let (xfer, _, written) = s.sd.xfer_offsets()[0].clone();
        let mut at = written;
        for _ in 0..3 {
            let end = (at as usize + 1000).min(data.len());
            s.sd.write_chunk(
                &WriteChunk {
                    xfer,
                    off: at,
                    data: Bytes(data[at as usize..end].to_vec()),
                },
                false,
            )
            .unwrap();
            at = end as u64;
        }
        at - written
    });
    assert_eq!(jumped, 3000);
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(t.sim.root().join("w.bin")).unwrap(), data);
    assert_eq!(begins(&t), 1, "continued, not restarted");
    no_device_leftovers(&t);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn hash_mismatch_is_a_failed_transfer_and_leaves_no_file() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "b.bin", &bytes(10_000, 2));
    t.sim.set_faults(Faults {
        corrupt_storage: true,
        ..Faults::default()
    });
    let mut progress = t.h.subscribe_transfers();
    let r = push(&t, &local, "/b.bin").await;
    assert_eq!(r.state, XferState::Failed);
    // contract: a device rejection carries the device ERR code (v1: hash mismatch is ERR 7)
    let e = r.error.clone().expect("error");
    assert_eq!(e.code, 7, "{e:?}");
    assert!(e.message.contains("hash mismatch"), "{e:?}");
    let d = e.data.expect("device data");
    assert_eq!(d["device_code"], 7);
    assert_eq!(d["device_msg"], "hash mismatch");
    assert!(
        !t.sim.root().join("b.bin").exists(),
        "atomic: nothing renamed into place"
    );
    no_device_leftovers(&t);
    let mut states = vec![];
    while let Ok(p) = progress.try_recv() {
        states.push(p.state);
    }
    assert_eq!(states.last(), Some(&XferState::Failed));
    // the waiting Rust convenience returns the device error itself
    match t.h.files_push(local.to_str().unwrap(), "/b.bin").await {
        Err(ServiceError::Device { code, msg }) => {
            assert_eq!(code, m80_proto::msg::ErrorCode::Internal);
            assert_eq!(msg, "hash mismatch");
        }
        other => panic!("expected the device error, got {other:?}"),
    }

    // The device recovers: the same push succeeds once storage is healthy.
    t.sim.set_faults(Faults::default());
    assert_eq!(push(&t, &local, "/b.bin").await.state, XferState::Done);
    assert!(t.sim.root().join("b.bin").exists());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_push_frees_the_device_transfer() {
    // Every chunk refused (ERR 2 without next): the push gives up after the resync limit, and
    // ends the device's upload so its staged data is deleted and the next push is not busy.
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "f.bin", &bytes(50_000, 3));
    t.sim.set_faults(Faults {
        reject_chunk_rate: 1.0,
        ..Faults::default()
    });
    let r = push(&t, &local, "/f.bin").await;
    assert_eq!(r.state, XferState::Failed);
    assert_eq!(r.error.unwrap().code, 2, "device ERR code");
    assert!(!t.sim.root().join("f.bin").exists());
    no_device_leftovers(&t);
    t.sim.set_faults(Faults::default());
    assert_eq!(push(&t, &local, "/f.bin").await.state, XferState::Done);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_survives_a_lossy_link() {
    let t = start(|c| c.seed = 99, |c| c.link.retries = 6);
    t.linked(1).await;
    t.sim.set_faults(Faults {
        corrupt_rate: 0.1,
        drop_rate: 0.1,
        duplicate_rate: 0.1,
        drop_rx_rate: 0.05,
        ..Faults::default()
    });
    let src = tempfile::tempdir().unwrap();
    let data = bytes(60_000, 3);
    let local = write_file(src.path(), "c.bin", &data);
    let r = push(&t, &local, "/c.bin").await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(t.sim.root().join("c.bin")).unwrap(), data);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_with_small_frames_and_empty_file() {
    let t = start(|c| c.max_frame = 256, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(5_000, 4);
    let local = write_file(src.path(), "d.bin", &data);
    assert_eq!(push(&t, &local, "/d.bin").await.state, XferState::Done);
    assert_eq!(std::fs::read(t.sim.root().join("d.bin")).unwrap(), data);
    assert!(chunks(&t) > 20, "small chunks");

    let empty = write_file(src.path(), "empty", b"");
    let r = push(&t, &empty, "/empty").await;
    assert_eq!((r.state, r.bytes, r.total), (XferState::Done, 0, 0));
    assert_eq!(std::fs::read(t.sim.root().join("empty")).unwrap(), b"");
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn device_restart_mid_push_restarts_the_upload() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(400_000, 5);
    let local = write_file(src.path(), "big.bin", &data);
    // Slow link: 20 ms per device frame, so the push takes a while of virtual time.
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(20),
        ..Faults::default()
    });
    let mut notes = t.h.subscribe_transfers();
    let id = files(&t)
        .push(&t.h, local.to_str().unwrap(), "/big.bin")
        .unwrap()
        .xfer_id;
    t.sim_until("transfer started", |s| s.count(2, fm::WRITE_CHUNK) >= 5)
        .await;
    t.sim.restart_for(Duration::from_secs(2));
    t.sim.set_faults(Faults::default());
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(t.sim.root().join("big.bin")).unwrap(), data);
    assert_eq!(
        begins(&t),
        2,
        "a new boot has no partial upload: started over"
    );
    assert!(t.h.link().state().linked().unwrap().generation >= 2);
    no_device_leftovers(&t);
    // the restart shows as bytes going back to 0 while still running
    let mut seen = vec![];
    while let Ok(n) = notes.try_recv() {
        seen.push((n.state, n.bytes));
    }
    let went_back = seen
        .windows(2)
        .any(|w| w[0].0 == XferState::Running && w[1].0 == XferState::Running && w[1].1 < w[0].1);
    assert!(went_back, "{seen:?}");
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn reconnect_to_the_same_boot_resumes_the_device_upload() {
    // A device that keeps its partial upload across the reconnect (no discard on HELLO): the
    // service probes it and continues instead of starting over.
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.update(|s| s.sd.keep_xfers_on_hello = true);
    let src = tempfile::tempdir().unwrap();
    let data = bytes(300_000, 8);
    let local = write_file(src.path(), "k.bin", &data);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    let id = files(&t)
        .push(&t.h, local.to_str().unwrap(), "/k.bin")
        .unwrap()
        .xfer_id;
    t.sim_until("upload under way", |s| {
        s.count(FILES, fm::WRITE_CHUNK) >= 20
    })
    .await;
    let held = t.sim.with(|s| s.sd.xfer_offsets()[0].2);
    assert!(held > 0);
    t.sim.drop_connection();
    t.sim.set_faults(Faults::default());
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(t.sim.root().join("k.bin")).unwrap(), data);
    assert_eq!(begins(&t), 1, "resumed the device's transfer");
    assert!(
        chunks(&t) < 300_000 / 3840 + 10,
        "no full re-send: {}",
        chunks(&t)
    );
    assert!(t.h.link().state().linked().unwrap().generation >= 2);
    no_device_leftovers(&t);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn reconnect_after_the_device_discarded_the_upload_restarts_it() {
    // v1 devices discard an unfinished upload on HELLO: the probe finds nothing, so the upload
    // starts over on the same boot.
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let data = bytes(300_000, 9);
    let local = write_file(src.path(), "v.bin", &data);
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(10),
        ..Faults::default()
    });
    let id = files(&t)
        .push(&t.h, local.to_str().unwrap(), "/v.bin")
        .unwrap()
        .xfer_id;
    t.sim_until("upload under way", |s| {
        s.count(FILES, fm::WRITE_CHUNK) >= 20
    })
    .await;
    let boot = t.sim.with(|s| s.boot_id);
    t.sim.drop_connection();
    t.sim.set_faults(Faults::default());
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Done, "{r:?}");
    assert_eq!(std::fs::read(t.sim.root().join("v.bin")).unwrap(), data);
    assert_eq!(t.sim.with(|s| s.boot_id), boot, "same boot");
    assert_eq!(begins(&t), 2, "started over");
    no_device_leftovers(&t);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_fails_when_the_device_does_not_come_back() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "gone.bin", &bytes(400_000, 5));
    t.sim.set_faults(Faults {
        delay: Duration::from_millis(20),
        ..Faults::default()
    });
    let id = files(&t)
        .push(&t.h, local.to_str().unwrap(), "/gone.bin")
        .unwrap()
        .xfer_id;
    t.sim_until("transfer started", |s| s.count(2, fm::WRITE_CHUNK) >= 5)
        .await;
    t.sim.set_online(false);
    let r = wait(&t, id).await;
    assert_eq!(r.state, XferState::Failed);
    assert_eq!(r.error.unwrap().code, code::LINK_LOST);
    assert!(!t.sim.root().join("gone.bin").exists());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_validates_parameters() {
    let t = start(|_| {}, |_| {});
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "x", b"x");
    let l = local.to_str().unwrap();
    let f = |a: &str, b: &str| files(&t).push(&t.h, a, b).map(|_| ()).unwrap_err();
    t.sim.set_online(false);
    assert_eq!(f(l, "/x").error, ServiceError::NotLinked);
    t.sim.set_online(true);
    t.linked(1).await;
    for (local, remote, key) in [
        ("relative/x", "/x", "local"),
        (l, "/a/../x", "remote"),
        (l, "no-slash", "remote"),
        (l, "/", "remote"),
        (src.path().to_str().unwrap(), "/x", "local"),
    ] {
        let e = f(local, remote);
        assert!(
            matches!(e.error, ServiceError::InvalidParams(_)),
            "{local} {remote}: {e:?}"
        );
        assert_eq!(e.key, Some(key), "{local} {remote}");
        assert_eq!(e.to_rpc().data.unwrap()["key"], key);
    }
    let missing = src.path().join("missing");
    assert!(matches!(
        f(missing.to_str().unwrap(), "/x").error,
        ServiceError::Io(_)
    ));
    assert!(files(&t).transfers().transfers.is_empty(), "nothing queued");
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn push_requires_files_capability() {
    let t = start(|c| c.caps = vec!["stats".into()], |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let local = write_file(src.path(), "x", b"x");
    let e = files(&t)
        .push(&t.h, local.to_str().unwrap(), "/x")
        .unwrap_err();
    assert!(matches!(e.error, ServiceError::Unsupported(_)), "{e:?}");
    assert_eq!(e.to_rpc().code, code::UNSUPPORTED);
    t.shutdown().await;
}
