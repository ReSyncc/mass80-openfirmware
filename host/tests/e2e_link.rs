//! Service ⇄ simulator: handshake, time sync, stats cadence, reconnects, fault tolerance.
//! All tests use Tokio's paused clock over an in-memory transport: virtual hours pass in
//! milliseconds and cadences can be asserted exactly.

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::*;
use m80_link::LinkState;
use m80_proto::chan::control::{self, Reboot, RebootMode};
use m80_proto::chan::system::Subscribe;
use m80_sim::Faults;
use tokio::time::{sleep, Instant};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[tokio::test(start_paused = true)]
async fn handshake_then_time_sync_with_sane_values() {
    let t = start(
        |_| {},
        |c| {
            c.link.host_id = "00112233445566778899aabbccddeeff".into();
            c.link.host_name = "test-mac".into();
        },
    );
    let info = t.linked(1).await;
    assert_eq!(info.device.fw, "m80sim");
    assert_eq!(info.max_frame, 4096);
    assert!(info.device.has_cap("stats"));
    t.sim_until("TIME_SET", |s| !s.time_sets.is_empty()).await;
    t.sim.with(|s| {
        let hello = &s.hellos[0];
        assert_eq!(hello.proto, 1);
        assert_eq!(hello.host, "m80d");
        assert_eq!(hello.host_ver, env!("CARGO_PKG_VERSION"));
        assert_eq!(hello.max_frame, 4096);
        // Session identity (v1 clarifications).
        assert_eq!(
            hello.host_id.as_deref().map(m80_proto::to_hex).as_deref(),
            Some("00112233445566778899aabbccddeeff")
        );
        assert_eq!(hello.host_name.as_deref(), Some("test-mac"));
        assert_eq!(hello.profile_rev, None);
        let ts = &s.time_sets[0].msg;
        assert!(
            ts.unix_ms.abs_diff(now_ms()) < 5_000,
            "unix_ms {}",
            ts.unix_ms
        );
        assert!((-720..=840).contains(&ts.tz_min), "tz_min {}", ts.tz_min);
        // HELLO strictly precedes TIME_SET.
        assert_eq!(s.count(0, control::method::HELLO), 1);
    });
    let st = t.h.status();
    assert_eq!(st.link.state, "linked");
    assert_eq!(st.link.generation, 1);
    let d = st.link.device.unwrap();
    assert_eq!(d.device_id, "5e1180000001");
    assert_eq!(d.boot_id, Some(t.sim.with(|s| s.boot_id)));
    assert!(d.status.is_some(), "INFO fetched after HELLO");
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn time_sync_repeats_hourly() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim_until("first TIME_SET", |s| s.time_sets.len() == 1)
        .await;
    let first = t.sim.with(|s| s.time_sets[0].at);
    sleep(Duration::from_secs(3600 * 3 + 30)).await;
    t.sim.with(|s| {
        assert_eq!(s.time_sets.len(), 4, "initial + 3 hourly");
        for (i, r) in s.time_sets.iter().enumerate() {
            let d = r.at.duration_since(first).as_secs();
            assert!(d.abs_diff(3600 * i as u64) <= 1, "TIME_SET #{i} at +{d}s");
        }
    });
    assert_eq!(t.h.link().state().linked().unwrap().generation, 1);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn stats_default_cadence_is_one_second() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim_until("first STATS", |s| !s.stats.is_empty()).await;
    sleep(Duration::from_millis(10_050)).await;
    t.sim.with(|s| {
        assert!(
            (10..=12).contains(&s.stats.len()),
            "{} stats",
            s.stats.len()
        );
        for w in s.stats.windows(2) {
            assert_eq!(w[1].at - w[0].at, Duration::from_secs(1));
            assert_eq!(
                w[1].seq,
                w[0].seq.wrapping_add(1),
                "EVT seq is free-running"
            );
        }
        let st = &s.stats[0].stats;
        assert!(st.cpu.is_some() && st.mem_total.is_some() && st.ts.is_some());
        assert_eq!(s.bad_stats, 0);
    });
    let status = t.h.status();
    assert!(status.stats_stream.active);
    assert_eq!(status.stats_stream.interval_ms, 1000);
    assert!(status.last_stats.unwrap().cpu.is_some());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn stats_follow_device_subscription() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim
        .subscribe(500, Some(vec!["cpu".into(), "mem_used".into()]))
        .await
        .unwrap();
    let start_n = t.sim.with(|s| s.stats.len());
    sleep(Duration::from_millis(5_010)).await;
    t.sim.with(|s| {
        let new = &s.stats[start_n..];
        assert!((9..=11).contains(&new.len()), "{} stats in 5 s", new.len());
        for w in new.windows(2) {
            assert_eq!(w[1].at - w[0].at, Duration::from_millis(500));
        }
        let st = &new.last().unwrap().stats;
        assert!(st.cpu.is_some() && st.mem_used.is_some());
        assert!(st.cpu_cores.is_none() && st.mem_total.is_none() && st.ts.is_none());
    });
    let ss = t.h.status().stats_stream;
    assert_eq!(ss.interval_ms, 500);
    assert_eq!(ss.keys, Some(vec!["cpu".into(), "mem_used".into()]));

    // interval 0 stops the stream.
    t.sim.subscribe(0, None).await.unwrap();
    let n = t.sim.with(|s| s.stats.len());
    sleep(Duration::from_secs(10)).await;
    assert_eq!(t.sim.with(|s| s.stats.len()), n);
    assert!(!t.h.status().stats_stream.active);

    // Too-fast requests are clamped to stats.min_interval_ms (250 ms).
    t.sim.subscribe(10, None).await.unwrap();
    let n = t.sim.with(|s| s.stats.len());
    sleep(Duration::from_millis(2_010)).await;
    let got = t.sim.with(|s| s.stats.len()) - n;
    assert!((7..=9).contains(&got), "{got} stats in 2 s at 250 ms");
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn device_subscribe_before_link_settles_is_honoured() {
    // The sim sends SUBSCRIBE immediately after answering HELLO (before the host has fetched
    // INFO and published "linked").
    let t = start(
        |c| {
            c.subscribe = Some(Subscribe {
                interval_ms: 2000,
                keys: None,
            })
        },
        |_| {},
    );
    t.linked(1).await;
    sleep(Duration::from_millis(10_010)).await;
    t.sim.with(|s| {
        assert!((4..=6).contains(&s.stats.len()), "{} stats", s.stats.len());
        for w in s.stats.windows(2) {
            assert_eq!(w[1].at - w[0].at, Duration::from_secs(2));
        }
    });
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn no_stats_without_capability_unless_subscribed() {
    let t = start(|c| c.caps = vec!["files".into()], |_| {});
    t.linked(1).await;
    sleep(Duration::from_secs(5)).await;
    assert_eq!(t.sim.with(|s| s.stats_total), 0);
    assert!(!t.h.status().stats_stream.active);
    t.sim.subscribe(1000, None).await.unwrap();
    sleep(Duration::from_millis(3_010)).await;
    assert_eq!(t.sim.with(|s| s.stats_total), 3);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_while_unlinked() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    // Take the device away for a while: no stats, no time sync, state reports waiting.
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    rx.wait_for(|s| matches!(s, LinkState::Waiting { .. }))
        .await
        .unwrap();
    let (stats, times) = t.sim.with(|s| (s.stats_total, s.time_sets.len()));
    sleep(Duration::from_secs(4000)).await;
    assert_eq!(
        t.sim.with(|s| (s.stats_total, s.time_sets.len())),
        (stats, times)
    );
    let st = t.h.status();
    assert!(
        matches!(st.link.state.as_str(), "waiting" | "connecting"),
        "{}",
        st.link.state
    );
    assert_eq!(st.link.generation, 1, "last generation is still reported");
    assert!(!st.stats_stream.active);
    // Backoff is capped at 30 s, so the device is picked up within that once it returns.
    let back = Instant::now();
    t.sim.set_online(true);
    t.linked(2).await;
    assert!(
        back.elapsed() <= Duration::from_secs(31),
        "{:?}",
        back.elapsed()
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn device_restart_redoes_hello_and_time_set() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim_until("TIME_SET #1", |s| s.time_sets.len() == 1).await;
    sleep(Duration::from_secs(3)).await;
    t.sim.restart();
    let info = t.linked(2).await;
    assert_eq!(info.generation, 2);
    t.sim_until("TIME_SET #2", |s| s.time_sets.len() == 2).await;
    t.sim.with(|s| {
        assert_eq!(s.hellos.len(), 2);
        assert_eq!(s.boot_count, 2);
        assert_eq!(s.connections, 2);
        assert_eq!(s.time_sets[1].boot, 2, "TIME_SET sent to the new boot");
    });
    // Stats resume on the new session.
    let n = t.sim.with(|s| s.stats_total);
    sleep(Duration::from_millis(3_010)).await;
    assert!(t.sim.with(|s| s.stats_total) >= n + 3);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn restart_with_downtime_backs_off_and_recovers() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.restart_for(Duration::from_secs(5));
    let mut rx = t.h.watch_link();
    let w = rx
        .wait_for(|s| matches!(s, LinkState::Waiting { .. }))
        .await
        .unwrap()
        .clone();
    if let LinkState::Waiting { error, .. } = w {
        assert!(!error.is_empty());
    }
    t.linked(2).await;
    t.sim_until("TIME_SET #2", |s| s.time_sets.len() == 2).await;
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn in_place_reboot_is_detected_by_keepalive() {
    // Emulator-style: the transport stays open across the reboot; the keepalive INFO carries a
    // new boot_id (v1 clarifications; the uptime heuristic is gone).
    let t = start(|_| {}, |_| {});
    let first = t.linked(1).await;
    t.sim_until("TIME_SET #1", |s| s.time_sets.len() == 1).await;
    sleep(Duration::from_secs(20)).await;
    t.sim.reboot_in_place();
    let info = t.linked(2).await;
    assert_eq!(info.generation, 2);
    assert!(first.boot_id.is_some() && info.boot_id.is_some());
    assert_ne!(first.boot_id, info.boot_id);
    assert_eq!(info.boot_id, Some(t.sim.with(|s| s.boot_id)));
    t.sim_until("TIME_SET #2", |s| s.time_sets.len() == 2).await;
    t.sim.with(|s| {
        assert_eq!(s.connections, 1, "same transport");
        assert_eq!(s.hellos.len(), 2);
        assert_eq!(s.time_sets[1].boot, 2);
    });
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn reboot_command_round_trip() {
    for drops in [true, false] {
        let t = start(|c| c.reboot_drops_connection = drops, |_| {});
        t.linked(1).await;
        // Immediately after linking: the host re-handshakes after sending REBOOT (it does not
        // wait for the keepalive to see the new boot_id).
        t.h.link()
            .call(&Reboot {
                mode: RebootMode::Normal,
            })
            .await
            .unwrap();
        t.linked(2).await;
        t.sim.with(|s| {
            assert_eq!(s.reboots_requested, vec![RebootMode::Normal]);
            assert_eq!(s.boot_count, 2);
            assert_eq!(s.connections, if drops { 2 } else { 1 });
        });
        t.shutdown().await;
    }
}

#[tokio::test(start_paused = true)]
async fn devices_reboot_over_ipc_and_safemode_info() {
    // `devices.reboot` sends control.REBOOT with the mode (safe mode: docs/contracts/safemode); the
    // supervisor expects the restart and re-handshakes. INFO's boot_count / reset_reason reach the
    // `status` result.
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let st = t.h.link_status();
    let dev = st.device.expect("linked");
    let mut info = None;
    for _ in 0..600 {
        info = t.h.link_status().device.and_then(|d| d.status);
        if info.is_some() {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    let info = info.expect("INFO status (keepalive)");
    assert_eq!(info.boot_count, Some(0));
    assert_eq!(info.reset_reason.as_deref(), Some("poweron"));
    let v = serde_json::to_value(&info).unwrap();
    assert_eq!(v["reset_reason"], "poweron");
    assert_eq!(v["boot_count"], 0);
    assert!(dev.boot_id.is_some());
    for (i, mode) in ["safe", "bootloader", "normal"].into_iter().enumerate() {
        let r = m80d::ipc::dispatch(
            &t.h,
            "devices.reboot",
            Some(serde_json::json!({ "mode": mode })),
        )
        .await
        .unwrap();
        assert_eq!(r, serde_json::json!({}));
        t.linked(i as u64 + 2).await;
    }
    // default mode, and a bad one
    m80d::ipc::dispatch(&t.h, "devices.reboot", None)
        .await
        .unwrap();
    t.linked(5).await;
    let e = m80d::ipc::dispatch(
        &t.h,
        "devices.reboot",
        Some(serde_json::json!({"mode": "turbo"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, -32602);
    t.sim.with(|s| {
        assert_eq!(
            s.reboots_requested,
            vec![
                RebootMode::Safe,
                RebootMode::Bootloader,
                RebootMode::Normal,
                RebootMode::Normal
            ]
        );
    });
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn corrupted_dropped_and_duplicated_frames_are_tolerated() {
    let t = start(|c| c.seed = 1234, |c| c.link.retries = 6);
    t.linked(1).await;
    t.sim.set_faults(Faults {
        corrupt_rate: 0.15,
        drop_rate: 0.10,
        duplicate_rate: 0.10,
        drop_rx_rate: 0.05,
        ..Faults::default()
    });
    for i in 0..30u64 {
        t.h.settings_set("brightness", &serde_json::json!(i))
            .await
            .unwrap();
        let v = t.h.settings_get("brightness").await.unwrap();
        assert_eq!(v.value, serde_json::json!(i));
    }
    sleep(Duration::from_secs(120)).await; // keepalives under faults
    let session = t.h.link().session().unwrap();
    let st = session.stats();
    assert!(
        st.dropped_rx > 0,
        "corrupt frames were seen and dropped: {st:?}"
    );
    assert!(st.timeouts > 0, "some requests needed retries: {st:?}");
    assert_eq!(
        t.h.link().state().linked().unwrap().generation,
        1,
        "the link survived without reconnecting"
    );
    // Duplicate SETs (retries of an already-applied request) were answered from the dedupe cache,
    // so the device saw each logical request once or retried copies were idempotent anyway.
    assert!(t.sim.with(|s| s.count(0, control::method::SET)) >= 30);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn hung_device_is_dropped_and_reconnected() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    t.sim.set_faults(Faults {
        mute: true,
        ..Faults::default()
    });
    // keepalive (15 s) + 3 attempts × 2 s → link considered dead, then reconnect.
    let mut rx = t.h.watch_link();
    rx.wait_for(|s| !matches!(s, LinkState::Linked(_)))
        .await
        .unwrap();
    t.sim.set_faults(Faults::default());
    t.linked(2).await;
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn device_initiated_requests_are_answered() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    // PING from the device is echoed.
    let f = t
        .sim
        .request_raw(
            0,
            control::method::PING,
            m80_proto::Value::text("yo").to_canonical(),
        )
        .await
        .unwrap();
    assert_eq!(f.payload, m80_proto::Value::text("yo").to_canonical());
    // Unknown method → ERR 1; OPEN for a plugin without a host half → ERR 4.
    let e = t.sim.request_raw(1, 99, vec![]).await.unwrap_err();
    assert!(matches!(
        e,
        m80_link::LinkError::Remote {
            code: m80_proto::msg::ErrorCode::UnknownMethod,
            ..
        }
    ));
    // Channels the host does not serve → ERR 1 "unknown channel" (v1 clarifications), including
    // dynamic channels (none is open; this used to be ERR 4 "channel not open"). (15: a still reserved
    // channel; 9 went to the sound feature.)
    for c in [
        m80_proto::chan::FILES,
        m80_proto::chan::KEYBOARD,
        15,
        18,
        77,
    ] {
        match t.sim.request_raw(c, 1, vec![]).await.unwrap_err() {
            m80_link::LinkError::Remote { code, msg } => {
                assert_eq!(code, m80_proto::msg::ErrorCode::UnknownMethod, "chan {c}");
                assert_eq!(msg, "unknown channel", "chan {c}");
            }
            other => panic!("{other:?}"),
        }
    }
    let open = m80_proto::chan::control::Open {
        plugin: "nope".into(),
    };
    use m80_proto::msg::Message;
    let e = t
        .sim
        .request_raw(0, control::method::OPEN, open.encode())
        .await
        .unwrap_err();
    assert!(matches!(
        e,
        m80_link::LinkError::Remote {
            code: m80_proto::msg::ErrorCode::NotFound,
            ..
        }
    ));
    // Device log lines reach IPC subscribers.
    let mut logs = t.h.subscribe_log();
    t.sim.log(3, "ui", "hello host").await.unwrap();
    let l = logs.recv().await.unwrap();
    assert_eq!(
        (l.lvl, l.tag.as_str(), l.msg.as_str()),
        (3, "ui", "hello host")
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn small_negotiated_frame_is_respected() {
    let t = start(|c| c.max_frame = 256, |_| {});
    let info = t.linked(1).await;
    assert_eq!(info.max_frame, 256);
    t.sim_until("stats", |s| s.stats_total >= 2).await;
    assert_eq!(t.sim.with(|s| s.bad_stats), 0);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_closes_the_transport() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let sim = t.sim.clone();
    let h = t.h.clone();
    t.shutdown().await;
    assert_eq!(h.link().state(), LinkState::Stopped);
    for _ in 0..100 {
        if !sim.is_connected() {
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    assert!(!sim.is_connected());
    assert!(matches!(
        h.time_sync().await,
        Err(m80d::ServiceError::NotLinked)
    ));
}
