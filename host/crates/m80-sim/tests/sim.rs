//! Drives the simulator with a bare host-side session (no m80d), covering device behaviour the
//! service does not exercise.

use std::time::Duration;

use m80_link::{LinkError, Session, SessionConfig, SessionHandle};
use m80_proto::chan::control::{
    Close, Get, Hello, InfoReq, Open, Ping, Reboot, RebootMode, Set, TimeSet,
};
use m80_proto::chan::files::{Delete, List, Mkdir, Read, Stat, WriteBegin, WriteChunk, WriteEnd};
use m80_proto::chan::plugins::{Enable, ListReq, Rescan};
use m80_proto::msg::{Bytes, ErrorCode};
use m80_proto::{chan, Value};
use m80_sim::{Faults, Sim, SimConfig};
use sha2::{Digest, Sha256};
use tokio::sync::{broadcast, mpsc};

struct T {
    sim: Sim,
    host: SessionHandle,
    _dir: tempfile::TempDir,
}

fn setup(f: impl FnOnce(&mut SimConfig)) -> T {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = SimConfig::new(dir.path());
    f(&mut cfg);
    let sim = Sim::new(cfg).unwrap();
    let (a, b) = tokio::io::duplex(1 << 16);
    sim.attach(b);
    let (in_tx, in_rx) = mpsc::channel::<m80_link::IncomingRequest>(4);
    let (ev_tx, _) = broadcast::channel(4);
    // Answer device-initiated requests (none expected here) so nothing is left pending.
    tokio::spawn(async move {
        let mut rx = in_rx;
        while let Some(r) = rx.recv().await {
            r.error(ErrorCode::UnknownMethod, "test host").await;
        }
    });
    let host = Session::spawn(a, SessionConfig::default(), in_tx, ev_tx);
    T {
        sim,
        host,
        _dir: dir,
    }
}

fn hello() -> Hello {
    Hello {
        proto: 1,
        host: "test".into(),
        host_ver: "0".into(),
        max_frame: 4096,
        ..Hello::default()
    }
}

fn remote_code(e: LinkError) -> ErrorCode {
    match e {
        LinkError::Remote { code, .. } => code,
        other => panic!("expected ERR, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn control_methods() {
    let t = setup(|c| c.max_frame = 1024);
    let r = t.host.call(&hello()).await.unwrap();
    assert_eq!((r.proto, r.max_frame), (1, 1024));
    r.validate().unwrap();
    assert_eq!(t.sim.with(|s| s.negotiated_max_frame), 1024);

    let p = t.host.call(&Ping(Some(Value::from(42u64)))).await.unwrap();
    assert_eq!(p, Ping(Some(Value::from(42u64))));
    assert_eq!(t.host.call(&Ping(None)).await.unwrap(), Ping(None));

    tokio::time::sleep(Duration::from_millis(1500)).await;
    let i = t.host.call(&InfoReq).await.unwrap();
    assert!((1500..1600).contains(&i.uptime_ms), "{}", i.uptime_ms);
    assert_eq!(i.brightness, 80);
    assert!(i.sd_free <= i.sd_total);

    t.host
        .call(&TimeSet {
            unix_ms: 5,
            tz_min: 60,
            tz: Some("Europe/Berlin".into()),
        })
        .await
        .unwrap();
    assert_eq!(
        t.sim.with(|s| s.time_sets[0].msg.tz.clone()),
        Some("Europe/Berlin".into())
    );

    for (k, v, ok) in [
        ("brightness", Value::from(100u64), true),
        ("brightness", Value::from(101u64), false),
        ("brightness", Value::text("x"), false),
        ("sleep_timeout_s", Value::from(60u64), true),
        ("theme", Value::text("dark"), true),
        ("nonexistent", Value::Null, false),
    ] {
        let r = t
            .host
            .call(&Set {
                key: k.into(),
                value: v.clone(),
            })
            .await;
        assert_eq!(r.is_ok(), ok, "{k} = {v:?}");
    }
    assert_eq!(
        t.host
            .call(&Get {
                key: "theme".into()
            })
            .await
            .unwrap()
            .value,
        Value::text("dark")
    );
    assert_eq!(
        remote_code(t.host.call(&Get { key: "nope".into() }).await.unwrap_err()),
        ErrorCode::NotFound
    );
    // Unknown method, reserved keyboard channel, unknown channel → ERR 1; the clarifications fix
    // the message for channels nobody serves to "unknown channel".
    for (c, m, msg) in [
        (chan::CONTROL, 99, "unknown method"),
        (chan::KEYBOARD, 1, "unknown channel"),
        (77, 1, "unknown channel"),
    ] {
        match t.host.request_raw(c, m, vec![]).await.unwrap_err() {
            LinkError::Remote { code, msg: got } => {
                assert_eq!(
                    (code, got.as_str()),
                    (ErrorCode::UnknownMethod, msg),
                    "chan {c}"
                )
            }
            other => panic!("{other:?}"),
        }
    }
    // Malformed payload → ERR 2.
    assert_eq!(
        remote_code(
            t.host
                .request_raw(chan::CONTROL, 3, Value::text("x").to_canonical())
                .await
                .unwrap_err()
        ),
        ErrorCode::BadPayload
    );
    // Wrong protocol version → ERR 8.
    let mut h = hello();
    h.proto = 2;
    assert_eq!(
        remote_code(t.host.call(&h).await.unwrap_err()),
        ErrorCode::Unsupported
    );
}

#[tokio::test(start_paused = true)]
async fn files_over_the_protocol() {
    let t = setup(|_| {});
    t.host.call(&hello()).await.unwrap();
    t.host
        .call(&Mkdir {
            path: "/a/b".into(),
        })
        .await
        .unwrap();
    let data: Vec<u8> = (0..9000u32).map(|i| (i % 251) as u8).collect();
    let b = t
        .host
        .call(&WriteBegin {
            path: "/a/b/f.bin".into(),
            size: data.len() as u64,
            sha256: Sha256::digest(&data).into(),
        })
        .await
        .unwrap();
    let mut off = 0u64;
    for c in data.chunks(b.chunk as usize) {
        let r = t
            .host
            .call(&WriteChunk {
                xfer: b.xfer,
                off,
                data: Bytes(c.to_vec()),
            })
            .await
            .unwrap();
        off = r.next;
    }
    t.host.call(&WriteEnd { xfer: b.xfer }).await.unwrap();

    let st = t
        .host
        .call(&Stat {
            path: "/a/b/f.bin".into(),
        })
        .await
        .unwrap();
    assert_eq!((st.size, st.dir), (9000, false));
    let l = t
        .host
        .call(&List {
            path: "/a".into(),
            after: None,
        })
        .await
        .unwrap();
    assert_eq!(l.entries.len(), 1);
    assert!(l.entries[0].dir);

    let mut got = vec![];
    loop {
        let r = t
            .host
            .call(&Read {
                path: "/a/b/f.bin".into(),
                off: got.len() as u64,
                len: 100_000,
            })
            .await
            .unwrap();
        got.extend_from_slice(&r.data);
        if r.eof {
            break;
        }
    }
    assert_eq!(
        got, data,
        "READ is bounded by the frame size and pages to EOF"
    );

    assert_eq!(
        remote_code(
            t.host
                .call(&Delete {
                    path: "/a".into(),
                    recursive: Some(false)
                })
                .await
                .unwrap_err()
        ),
        ErrorCode::Denied
    );
    t.host
        .call(&Delete {
            path: "/a".into(),
            recursive: Some(true),
        })
        .await
        .unwrap();
    assert_eq!(
        remote_code(t.host.call(&Stat { path: "/a".into() }).await.unwrap_err()),
        ErrorCode::NotFound
    );
    assert_eq!(
        remote_code(
            t.host
                .call(&Delete {
                    path: "/".into(),
                    recursive: Some(true)
                })
                .await
                .unwrap_err()
        ),
        ErrorCode::Denied
    );
}

#[tokio::test(start_paused = true)]
async fn plugin_channels() {
    let t = setup(|_| {});
    let pdir = t.sim.root().join("plugins/demo");
    std::fs::create_dir_all(&pdir).unwrap();
    std::fs::write(
        pdir.join("manifest.json"),
        r#"{"id":"demo","name":"Demo","version":"0.1.0"}"#,
    )
    .unwrap();
    t.host.call(&hello()).await.unwrap();
    t.host.call(&Rescan).await.unwrap();
    assert_eq!(t.host.call(&ListReq).await.unwrap().plugins.len(), 1);
    // OPEN requires the plugin to be enabled.
    assert_eq!(
        remote_code(
            t.host
                .call(&Open {
                    plugin: "demo".into()
                })
                .await
                .unwrap_err()
        ),
        ErrorCode::NotFound
    );
    t.host.call(&Enable { id: "demo".into() }).await.unwrap();
    let a = t
        .host
        .call(&Open {
            plugin: "demo".into(),
        })
        .await
        .unwrap();
    let b = t
        .host
        .call(&Open {
            plugin: "demo".into(),
        })
        .await
        .unwrap();
    // v1 clarifications: the device allocates odd ids (was 16, 17 before).
    assert_eq!((a.chan, b.chan), (17, 19));
    assert!(chan::is_device_allocated(a.chan) && chan::is_device_allocated(b.chan));
    t.host.call(&Close { chan: a.chan }).await.unwrap();
    assert_eq!(
        remote_code(t.host.call(&Close { chan: a.chan }).await.unwrap_err()),
        ErrorCode::NotFound
    );
    assert_eq!(
        t.host
            .call(&Open {
                plugin: "demo".into()
            })
            .await
            .unwrap()
            .chan,
        17
    );
}

#[tokio::test(start_paused = true)]
async fn boot_window_and_mute_drop_requests() {
    let t = setup(|c| c.boot_time = Duration::from_secs(1));
    t.host.call(&hello()).await.unwrap();
    t.sim.reboot_in_place();
    let start = tokio::time::Instant::now();
    // The first attempt lands in the boot window and is ignored; the retry 2 s later succeeds.
    t.host.call(&Ping(None)).await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(2));
    assert_eq!(t.sim.with(|s| s.boot_count), 2);

    t.sim.set_faults(Faults {
        mute: true,
        ..Faults::default()
    });
    assert!(matches!(
        t.host.call(&Ping(None)).await,
        Err(LinkError::Timeout { attempts: 3 })
    ));
    t.sim.set_faults(Faults::default());
    t.host.call(&Ping(None)).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn reboot_request_is_recorded() {
    let t = setup(|c| c.reboot_drops_connection = true);
    t.host.call(&hello()).await.unwrap();
    t.host
        .call(&Reboot {
            mode: RebootMode::Bootloader,
        })
        .await
        .unwrap();
    let e = t.host.closed().await;
    assert!(matches!(e, LinkError::Io(_)), "{e:?}");
    t.sim.with(|s| {
        assert_eq!(s.reboots_requested, vec![RebootMode::Bootloader]);
        assert_eq!(s.boot_count, 2);
    });
}

// ---------------------------------------------------------------------------------------------
// v1 clarifications

#[tokio::test(start_paused = true)]
async fn boot_id_changes_on_every_boot_and_matches_info() {
    let t = setup(|c| c.reboot_drops_connection = false);
    let r = t.host.call(&hello()).await.unwrap();
    let first = r.boot_id.expect("HELLO carries boot_id");
    assert_eq!(t.host.call(&InfoReq).await.unwrap().boot_id, Some(first));
    t.sim.reboot_in_place();
    tokio::time::sleep(Duration::from_secs(1)).await; // past the boot window
    let second = t.host.call(&InfoReq).await.unwrap().boot_id.unwrap();
    assert_ne!(first, second);
    assert_eq!(t.host.call(&hello()).await.unwrap().boot_id, Some(second));
    // Deterministic for a given seed.
    let again = setup(|_| {});
    assert_eq!(again.sim.with(|s| s.boot_id), first);
}

#[tokio::test(start_paused = true)]
async fn hello_session_identity_is_recorded_and_readable() {
    let t = setup(|_| {});
    assert_eq!(
        t.host
            .call(&Get {
                key: "link.host_id".into()
            })
            .await
            .unwrap()
            .value,
        Value::Null
    );
    let h = Hello {
        host_id: Some(Bytes(vec![0xAB; 16])),
        host_name: Some("desk".into()),
        ..hello()
    };
    t.host.call(&h).await.unwrap();
    assert_eq!(get(&t, "link.host_id").await, Value::Bytes(vec![0xAB; 16]));
    assert_eq!(get(&t, "link.host_name").await, Value::text("desk"));
}

async fn get(t: &T, key: &str) -> Value {
    t.host.call(&Get { key: key.into() }).await.unwrap().value
}

#[tokio::test(start_paused = true)]
async fn hello_clears_the_duplicate_cache() {
    let t = setup(|_| {});
    t.host.call(&hello()).await.unwrap();
    // Two raw requests with the same (chan, seq) and payload: the second is a "retry" and is
    // answered from the cache without reaching the handler...
    let ping = |seq: u16| {
        m80_proto::Frame::new(chan::CONTROL, m80_proto::Kind::Req, seq, 7, {
            use m80_proto::msg::Message;
            Get {
                key: "brightness".into(),
            }
            .encode()
        })
    };
    let gets = || t.sim.with(|s| s.count(chan::CONTROL, 7));
    let (dup, mut dev_side) = raw_pair(&t);
    dup.send(&mut dev_side, ping(0x4242)).await;
    dup.send(&mut dev_side, ping(0x4242)).await;
    assert_eq!(gets(), 1, "retry answered from the cache");
    // ...but after a HELLO, the same (chan, seq) is a new request again.
    dup.send(
        &mut dev_side,
        m80_proto::Frame::new(chan::CONTROL, m80_proto::Kind::Req, 0x4243, 1, {
            use m80_proto::msg::Message;
            hello().encode()
        }),
    )
    .await;
    dup.send(&mut dev_side, ping(0x4242)).await;
    assert_eq!(gets(), 2, "HELLO cleared the cache");
}

/// A raw byte-level host attached to the simulator (to send exact frames, e.g. same-seq retries).
struct Raw;
struct RawIo {
    io: tokio::io::DuplexStream,
    deframer: m80_proto::Deframer,
}

fn raw_pair(t: &T) -> (Raw, RawIo) {
    let (a, b) = tokio::io::duplex(1 << 16);
    t.sim.attach(b);
    (
        Raw,
        RawIo {
            io: a,
            deframer: m80_proto::Deframer::default(),
        },
    )
}

impl Raw {
    /// Sends a REQ and waits for the reply with the same seq.
    async fn send(&self, d: &mut RawIo, f: m80_proto::Frame) -> m80_proto::Frame {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        d.io.write_all(&f.encode().unwrap()).await.unwrap();
        let mut buf = [0u8; 4096];
        loop {
            let n = d.io.read(&mut buf).await.unwrap();
            assert!(n > 0, "sim closed the connection");
            if let Some(r) = d
                .deframer
                .feed(&buf[..n])
                .into_iter()
                .find(|r| r.seq == f.seq)
            {
                return r;
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn reboot_retry_does_not_schedule_a_second_reboot() {
    let t = setup(|c| {
        c.reboot_drops_connection = false;
        c.boot_time = Duration::from_millis(10);
    });
    t.host.call(&hello()).await.unwrap();
    let (raw, mut d) = raw_pair(&t);
    let reboot = |seq| {
        use m80_proto::msg::Message;
        m80_proto::Frame::new(
            chan::CONTROL,
            m80_proto::Kind::Req,
            seq,
            5,
            Reboot {
                mode: RebootMode::Normal,
            }
            .encode(),
        )
    };
    assert_eq!(
        raw.send(&mut d, reboot(0x500)).await.kind,
        m80_proto::Kind::Rsp
    );
    // Same seq: a retry, answered from the cache (the handler does not even see it).
    assert_eq!(
        raw.send(&mut d, reboot(0x500)).await.kind,
        m80_proto::Kind::Rsp
    );
    // Different seq while the reboot is pending: acknowledged, nothing scheduled.
    assert_eq!(
        raw.send(&mut d, reboot(0x501)).await.kind,
        m80_proto::Kind::Rsp
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    t.sim.with(|s| {
        assert_eq!(s.boot_count, 2, "exactly one reboot");
        assert_eq!(
            s.reboots_requested.len(),
            2,
            "the cached retry never reached the handler"
        );
        assert!(!s.reboot_pending);
    });
}

#[tokio::test(start_paused = true)]
async fn max_frame_floor_is_256() {
    let t = setup(|_| {});
    let h = Hello {
        max_frame: 100,
        ..hello()
    };
    t.host.call(&h).await.unwrap();
    assert_eq!(t.sim.with(|s| s.negotiated_max_frame), 256);
}

#[tokio::test(start_paused = true)]
async fn files_clarifications() {
    let t = setup(|_| {});
    t.host.call(&hello()).await.unwrap();
    // MKDIR creates parents and succeeds if the directory exists.
    t.host
        .call(&Mkdir {
            path: "/x/y/z".into(),
        })
        .await
        .unwrap();
    t.host
        .call(&Mkdir {
            path: "/x/y/z".into(),
        })
        .await
        .unwrap();
    let data = b"0123456789".to_vec();
    let begin = |sha: [u8; 32]| WriteBegin {
        path: "/x/y/z/f".into(),
        size: data.len() as u64,
        sha256: sha,
    };
    let b = t
        .host
        .call(&begin(Sha256::digest(&data).into()))
        .await
        .unwrap();
    let chunk = |off: u64, d: &[u8]| WriteChunk {
        xfer: b.xfer,
        off,
        data: Bytes(d.to_vec()),
    };
    assert_eq!(t.host.call(&chunk(0, &data[..4])).await.unwrap().next, 4);
    // Unexpected offset → ERR 2; the transfer survives and resumes from `next`.
    assert_eq!(
        remote_code(t.host.call(&chunk(8, &data[8..])).await.unwrap_err()),
        ErrorCode::BadPayload
    );
    assert_eq!(
        remote_code(t.host.call(&chunk(0, &data[..4])).await.unwrap_err()),
        ErrorCode::BadPayload
    );
    assert_eq!(t.host.call(&chunk(4, &data[4..])).await.unwrap().next, 10);
    t.host.call(&WriteEnd { xfer: b.xfer }).await.unwrap();
    // Hash mismatch → ERR 7 "hash mismatch", no file left behind.
    let b = t.host.call(&begin([0; 32])).await.unwrap();
    t.host
        .call(&WriteChunk {
            xfer: b.xfer,
            off: 0,
            data: Bytes(b"9876543210".to_vec()),
        })
        .await
        .unwrap();
    match t.host.call(&WriteEnd { xfer: b.xfer }).await.unwrap_err() {
        LinkError::Remote { code, msg } => {
            assert_eq!((code, msg.as_str()), (ErrorCode::Internal, "hash mismatch"))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read(t.sim.root().join("x/y/z/f")).unwrap(), data);
    // 60 s of inactivity discards an unfinished upload; so does HELLO.
    let b = t
        .host
        .call(&begin(Sha256::digest(&data).into()))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(61)).await;
    assert_eq!(
        remote_code(
            t.host
                .call(&WriteChunk {
                    xfer: b.xfer,
                    off: 0,
                    data: Bytes(data.clone()),
                })
                .await
                .unwrap_err()
        ),
        ErrorCode::NotFound
    );
    t.host
        .call(&begin(Sha256::digest(&data).into()))
        .await
        .unwrap();
    assert_eq!(t.sim.with(|s| s.sd.open_xfers()), 1);
    t.host.call(&hello()).await.unwrap();
    assert_eq!(t.sim.with(|s| s.sd.open_xfers()), 0);
}
