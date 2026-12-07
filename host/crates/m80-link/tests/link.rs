//! Link-layer tests against a scripted fake device speaking raw frames over an in-memory duplex.
//! All timing-dependent tests run with Tokio's paused clock, so they are fast and deterministic.

use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_link::handshake::{handshake, HelloConfig};
use m80_link::{
    BoxTransport, FaultAction, FaultInjector, FnConnector, IncomingRequest, Link, LinkConfig,
    LinkError, LinkState, Session, SessionConfig, SessionHandle,
};
use m80_proto::chan::control::{self, Hello, HelloRsp, Info, Ping};
use m80_proto::chan::system::{self, Subscribe};
use m80_proto::msg::{Ack, Bytes, ErrPayload, ErrorCode, Message};
use m80_proto::{chan, Deframer, Frame, Kind, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;

/// Raw-frame fake device.
struct Fake {
    io: DuplexStream,
    deframer: Deframer,
    queue: std::collections::VecDeque<Frame>,
}

impl Fake {
    fn new(io: DuplexStream) -> Self {
        Fake {
            io,
            deframer: Deframer::default(),
            queue: Default::default(),
        }
    }

    async fn recv(&mut self) -> Option<Frame> {
        loop {
            if let Some(f) = self.queue.pop_front() {
                return Some(f);
            }
            let mut buf = [0u8; 1024];
            let n = self.io.read(&mut buf).await.ok()?;
            if n == 0 {
                return None;
            }
            self.queue.extend(self.deframer.feed(&buf[..n]));
        }
    }

    async fn send(&mut self, f: Frame) {
        let w = f.encode().unwrap();
        self.io.write_all(&w).await.unwrap();
    }

    async fn reply(&mut self, req: &Frame, payload: Vec<u8>) {
        self.send(Frame::new(
            req.chan,
            Kind::Rsp,
            req.seq,
            req.method,
            payload,
        ))
        .await;
    }
}

fn session_pair(
    cfg: SessionConfig,
) -> (
    SessionHandle,
    mpsc::Receiver<IncomingRequest>,
    broadcast::Sender<Frame>,
    Fake,
) {
    let (a, b) = tokio::io::duplex(64 * 1024);
    let (in_tx, in_rx) = mpsc::channel(8);
    let (ev_tx, _) = broadcast::channel(16);
    let h = Session::spawn(a, cfg, in_tx, ev_tx.clone());
    (h, in_rx, ev_tx, Fake::new(b))
}

fn hello_rsp(max_frame: u32, proto: u32) -> HelloRsp {
    hello_rsp_boot(max_frame, proto, None)
}

fn hello_rsp_boot(max_frame: u32, proto: u32, boot_id: Option<u64>) -> HelloRsp {
    HelloRsp {
        proto,
        fw: "fake".into(),
        fw_ver: "9.9".into(),
        device_id: Bytes(vec![1, 2, 3, 4, 5, 6]),
        max_frame,
        caps: vec!["stats".into(), "files".into()],
        boot_id,
    }
}

fn info(uptime_ms: u64) -> Info {
    info_boot(uptime_ms, None)
}

fn info_boot(uptime_ms: u64, boot_id: Option<u64>) -> Info {
    Info {
        uptime_ms,
        heap_free: 1,
        psram_free: 2,
        sd_total: 3,
        sd_free: 4,
        brightness: 50,
        boot_id,
        ..Info::default()
    }
}

#[tokio::test(start_paused = true)]
async fn concurrent_requests_are_correlated_out_of_order() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let h2 = h.clone();
    let a = tokio::spawn(async move { h2.call(&Ping(Some(Value::text("a")))).await });
    let h3 = h.clone();
    let b = tokio::spawn(async move { h3.call(&Ping(Some(Value::text("b")))).await });
    let r1 = dev.recv().await.unwrap();
    let r2 = dev.recv().await.unwrap();
    assert_ne!(r1.seq, r2.seq);
    // Answer in reverse order, echoing payloads.
    dev.reply(&r2, r2.payload.clone()).await;
    dev.reply(&r1, r1.payload.clone()).await;
    assert_eq!(a.await.unwrap().unwrap(), Ping(Some(Value::text("a"))));
    assert_eq!(b.await.unwrap().unwrap(), Ping(Some(Value::text("b"))));
}

#[tokio::test(start_paused = true)]
async fn timeout_retries_with_same_seq() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let start = Instant::now();
    let call = tokio::spawn(async move { h.call(&Ping(None)).await });
    let a1 = dev.recv().await.unwrap();
    let a2 = dev.recv().await.unwrap();
    let a3 = dev.recv().await.unwrap();
    assert_eq!((a1.seq, a1.chan), (a2.seq, a2.chan));
    assert_eq!(a2.seq, a3.seq);
    dev.reply(&a3, vec![]).await;
    assert_eq!(call.await.unwrap().unwrap(), Ping(None));
    let el = start.elapsed();
    assert!(
        el >= Duration::from_secs(4) && el < Duration::from_secs(5),
        "{el:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn timeout_exhausted_reports_attempts() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig {
        retries: 1,
        request_timeout: Duration::from_millis(500),
        ..SessionConfig::default()
    });
    let call = tokio::spawn(async move { h.call(&Ping(None)).await });
    dev.recv().await.unwrap();
    dev.recv().await.unwrap();
    assert_eq!(call.await.unwrap(), Err(LinkError::Timeout { attempts: 2 }));
}

#[tokio::test(start_paused = true)]
async fn late_response_after_timeout_is_ignored() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig {
        retries: 0,
        ..SessionConfig::default()
    });
    let hh = h.clone();
    let call = tokio::spawn(async move { hh.call(&Ping(None)).await });
    let r = dev.recv().await.unwrap();
    assert!(matches!(
        call.await.unwrap(),
        Err(LinkError::Timeout { .. })
    ));
    dev.reply(&r, vec![]).await; // late
                                 // Session still healthy.
    let call = tokio::spawn(async move { h.call(&Ping(Some(Value::from(1u64)))).await });
    let r = dev.recv().await.unwrap();
    dev.reply(&r, r.payload.clone()).await;
    assert_eq!(call.await.unwrap().unwrap(), Ping(Some(Value::from(1u64))));
}

#[tokio::test(start_paused = true)]
async fn err_frame_maps_to_remote_error() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let call = tokio::spawn(async move { h.call(&control::Get { key: "nope".into() }).await });
    let r = dev.recv().await.unwrap();
    assert_eq!((r.chan, r.method), (chan::CONTROL, control::method::GET));
    dev.send(Frame::new(
        r.chan,
        Kind::Err,
        r.seq,
        r.method,
        ErrPayload::new(ErrorCode::NotFound, "no such key").encode(),
    ))
    .await;
    assert_eq!(
        call.await.unwrap(),
        Err(LinkError::Remote {
            code: ErrorCode::NotFound,
            msg: "no such key".into()
        })
    );
}

#[tokio::test(start_paused = true)]
async fn bad_response_payload_is_reported() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let call = tokio::spawn(async move { h.call(&control::InfoReq).await });
    let r = dev.recv().await.unwrap();
    dev.reply(&r, Value::text("not a map").to_canonical()).await;
    assert!(matches!(call.await.unwrap(), Err(LinkError::Payload(_))));
}

#[tokio::test(start_paused = true)]
async fn oversized_request_fails_locally() {
    let (h, _in, _ev, _dev) = session_pair(SessionConfig::default());
    h.set_max_frame_tx(256);
    let r = h
        .request_raw(chan::FILES, 4, vec![0x41; 300])
        .await
        .unwrap_err();
    assert!(matches!(r, LinkError::Frame(_)), "{r:?}");
}

#[tokio::test(start_paused = true)]
async fn incoming_request_is_answered_and_retries_are_replayed() {
    let (_h, mut incoming, _ev, mut dev) = session_pair(SessionConfig::default());
    let sub = Subscribe {
        interval_ms: 500,
        keys: None,
    };
    let req = Frame::new(
        chan::SYSTEM,
        Kind::Req,
        77,
        system::method::SUBSCRIBE,
        sub.encode(),
    );
    dev.send(req.clone()).await;
    let r = incoming.recv().await.unwrap();
    assert_eq!(r.decode::<Subscribe>().unwrap(), sub);
    r.respond(&Ack {}).await;
    let rsp = dev.recv().await.unwrap();
    assert_eq!((rsp.kind, rsp.seq), (Kind::Rsp, 77));

    // Retry of the same request: replayed from cache, handler not invoked again.
    dev.send(req.clone()).await;
    let rsp2 = dev.recv().await.unwrap();
    assert_eq!(rsp2, rsp);
    assert!(incoming.try_recv().is_err());

    // Same seq, different content: a new request.
    let other = Subscribe {
        interval_ms: 0,
        keys: None,
    };
    dev.send(Frame::new(
        chan::SYSTEM,
        Kind::Req,
        77,
        system::method::SUBSCRIBE,
        other.encode(),
    ))
    .await;
    let r = incoming.recv().await.unwrap();
    assert_eq!(r.decode::<Subscribe>().unwrap(), other);
    r.respond(&Ack {}).await;
}

#[tokio::test(start_paused = true)]
async fn dropped_incoming_request_gets_internal_error() {
    let (_h, mut incoming, _ev, mut dev) = session_pair(SessionConfig::default());
    dev.send(Frame::new(
        chan::CONTROL,
        Kind::Req,
        5,
        control::method::PING,
        vec![],
    ))
    .await;
    drop(incoming.recv().await.unwrap());
    let rsp = dev.recv().await.unwrap();
    assert_eq!(rsp.kind, Kind::Err);
    assert_eq!(
        ErrPayload::decode(&rsp.payload).unwrap().code,
        ErrorCode::Internal
    );
}

#[tokio::test(start_paused = true)]
async fn no_handler_means_unknown_method_and_full_queue_means_busy() {
    let (a, b) = tokio::io::duplex(4096);
    let (in_tx, in_rx) = mpsc::channel(1);
    let (ev_tx, _) = broadcast::channel(4);
    let _h = Session::spawn(a, SessionConfig::default(), in_tx, ev_tx);
    let mut dev = Fake::new(b);
    for seq in [1, 2] {
        dev.send(Frame::new(chan::CONTROL, Kind::Req, seq, 2, vec![]))
            .await;
    }
    let rsp = dev.recv().await.unwrap();
    assert_eq!(rsp.seq, 2);
    assert_eq!(
        ErrPayload::decode(&rsp.payload).unwrap().code,
        ErrorCode::Busy
    );
    drop(in_rx); // queued request 1 is dropped -> ERR internal; new ones -> unknown method
    let rsp = dev.recv().await.unwrap();
    assert_eq!(rsp.seq, 1);
    dev.send(Frame::new(chan::CONTROL, Kind::Req, 3, 2, vec![]))
        .await;
    let rsp = dev.recv().await.unwrap();
    assert_eq!(rsp.seq, 3);
    assert_eq!(
        ErrPayload::decode(&rsp.payload).unwrap().code,
        ErrorCode::UnknownMethod
    );
}

#[tokio::test(start_paused = true)]
async fn events_are_broadcast_and_notify_sends_evt() {
    let (h, _in, ev, mut dev) = session_pair(SessionConfig::default());
    let mut sub = ev.subscribe();
    dev.send(Frame::new(chan::LOG, Kind::Evt, 9, 1, vec![0xa0]))
        .await;
    let e = sub.recv().await.unwrap();
    assert_eq!((e.chan, e.seq), (chan::LOG, 9));

    h.notify(chan::SYSTEM, system::method::STATS, vec![0xa0])
        .await
        .unwrap();
    h.notify(chan::SYSTEM, system::method::STATS, vec![0xa0])
        .await
        .unwrap();
    let e1 = dev.recv().await.unwrap();
    let e2 = dev.recv().await.unwrap();
    assert_eq!(e1.kind, Kind::Evt);
    assert_eq!(e2.seq, e1.seq.wrapping_add(1));
}

#[tokio::test(start_paused = true)]
async fn transport_close_fails_pending_and_resolves_closed() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let hh = h.clone();
    let call = tokio::spawn(async move { hh.call(&Ping(None)).await });
    dev.recv().await.unwrap();
    drop(dev);
    assert!(matches!(call.await.unwrap(), Err(LinkError::Io(_))));
    assert!(matches!(h.closed().await, LinkError::Io(_)));
    assert!(h.is_closed());
    assert!(h.call(&Ping(None)).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn garbage_between_frames_is_tolerated() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let call = tokio::spawn(async move { h.call(&Ping(Some(Value::from(7u64)))).await });
    let r = dev.recv().await.unwrap();
    dev.io
        .write_all(&[0x11, 0x22, 0x00, 0x05, 0x00])
        .await
        .unwrap();
    let mut w = Frame::new(r.chan, Kind::Rsp, r.seq, r.method, r.payload.clone())
        .encode()
        .unwrap();
    let mut bad = w.clone();
    bad[3] ^= 0x40; // corrupt copy first
    dev.io.write_all(&bad).await.unwrap();
    dev.io.write_all(&w).await.unwrap();
    w.clear();
    assert_eq!(call.await.unwrap().unwrap(), Ping(Some(Value::from(7u64))));
}

#[derive(Debug, Default)]
struct DropEveryOther(AtomicU32);
impl FaultInjector for DropEveryOther {
    fn on_send(&self, _wire: &mut Vec<u8>) -> FaultAction {
        if self.0.fetch_add(1, Ordering::Relaxed).is_multiple_of(2) {
            FaultAction::Drop
        } else {
            FaultAction::Send
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fault_injector_drops_are_recovered_by_retry() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig {
        fault: Some(Arc::new(DropEveryOther::default())),
        ..SessionConfig::default()
    });
    let call = tokio::spawn(async move { h.call(&Ping(None)).await });
    let r = dev.recv().await.unwrap(); // first attempt was dropped; this is the retry
    dev.reply(&r, vec![]).await;
    assert!(call.await.unwrap().is_ok());
}

// ---------------------------------------------------------------------------------------------
// Handshake

async fn answer_hello(dev: &mut Fake, rsp: &HelloRsp) -> Hello {
    let r = dev.recv().await.unwrap();
    assert_eq!((r.chan, r.method), (chan::CONTROL, control::method::HELLO));
    let hello = Hello::decode(&r.payload).unwrap();
    dev.reply(&r, rsp.encode()).await;
    hello
}

#[tokio::test(start_paused = true)]
async fn handshake_negotiates_smaller_frame() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let hh = h.clone();
    let t = tokio::spawn(async move { handshake(&hh, &HelloConfig::default()).await });
    let hello = answer_hello(&mut dev, &hello_rsp(1024, 1)).await;
    assert_eq!(hello.proto, 1);
    assert_eq!(hello.host, "m80d");
    assert_eq!(hello.max_frame, 4096);
    let n = t.await.unwrap().unwrap();
    assert_eq!(n.max_frame, 1024);
    assert_eq!(h.max_frame_tx(), 1024);
    // Exactly the floor is fine.
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let hh = h.clone();
    let t = tokio::spawn(async move { handshake(&hh, &HelloConfig::default()).await });
    answer_hello(&mut dev, &hello_rsp(256, 1)).await;
    assert_eq!(t.await.unwrap().unwrap().max_frame, 256);
}

#[tokio::test(start_paused = true)]
async fn handshake_sends_session_identity() {
    let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
    let cfg = HelloConfig {
        host_id: Some([0x42; 16]),
        host_name: Some("studio-mac".into()),
        ..HelloConfig::default()
    };
    let t = tokio::spawn(async move { handshake(&h, &cfg).await });
    let hello = answer_hello(&mut dev, &hello_rsp_boot(4096, 1, Some(77))).await;
    assert_eq!(hello.host_id.as_deref(), Some(&[0x42u8; 16][..]));
    assert_eq!(hello.host_name.as_deref(), Some("studio-mac"));
    assert_eq!(hello.profile_rev, None, "no profile logic yet");
    assert_eq!(t.await.unwrap().unwrap().device.boot_id, Some(77));

    // Without identity configured the keys are omitted entirely (old devices see the v1 HELLO).
    let plain = HelloConfig::default().hello();
    assert!(plain.host_id.is_none() && plain.host_name.is_none());
    // A very long computer name is shortened so HELLO still fits in 256 bytes.
    let long = HelloConfig {
        host_id: Some([1; 16]),
        host_name: Some("é".repeat(150)),
        ..HelloConfig::default()
    }
    .hello();
    assert!(long.validate().is_ok());
    assert!(long.encode().len() + m80_proto::MIN_FRAME <= 256);
    assert!(long.host_name.unwrap().chars().all(|c| c == 'é'));
}

#[tokio::test(start_paused = true)]
async fn handshake_rejects_incompatible_devices() {
    // Another protocol major, or a device that cannot honour the 256-byte floor.
    for rsp in [hello_rsp(4096, 2), hello_rsp(64, 1), hello_rsp(255, 1)] {
        let (h, _in, _ev, mut dev) = session_pair(SessionConfig::default());
        let t = tokio::spawn(async move { handshake(&h, &HelloConfig::default()).await });
        answer_hello(&mut dev, &rsp).await;
        assert!(matches!(t.await.unwrap(), Err(LinkError::Incompatible(_))));
    }
}

// ---------------------------------------------------------------------------------------------
// Supervisor

/// Shared state of the scripted device: uptime and boot id (0 = the device reports none).
#[derive(Clone, Default)]
struct DevClock {
    uptime: Arc<AtomicU64>,
    boot: Arc<AtomicU64>,
}

impl DevClock {
    fn new(uptime: u64, boot: u64) -> Self {
        let c = DevClock::default();
        c.uptime.store(uptime, Ordering::SeqCst);
        c.boot.store(boot, Ordering::SeqCst);
        c
    }
    fn boot_id(&self) -> Option<u64> {
        Some(self.boot.load(Ordering::SeqCst)).filter(|b| *b != 0)
    }
}

/// Minimal scripted device: answers HELLO and INFO (uptime and boot id from shared counters),
/// PING; records method ids seen.
async fn basic_device(
    io: DuplexStream,
    clock: DevClock,
    seen: Arc<Mutex<Vec<u16>>>,
    answer_info: bool,
) {
    let mut dev = Fake::new(io);
    while let Some(f) = dev.recv().await {
        if f.kind != Kind::Req || f.chan != chan::CONTROL {
            continue;
        }
        seen.lock().unwrap().push(f.method);
        match f.method {
            control::method::HELLO => {
                dev.reply(&f, hello_rsp_boot(4096, 1, clock.boot_id()).encode())
                    .await
            }
            control::method::INFO if answer_info => {
                let i = info_boot(clock.uptime.load(Ordering::SeqCst), clock.boot_id());
                dev.reply(&f, i.encode()).await
            }
            control::method::PING => dev.reply(&f, f.payload.clone()).await,
            _ => {
                dev.send(Frame::new(
                    f.chan,
                    Kind::Err,
                    f.seq,
                    f.method,
                    ErrPayload::new(ErrorCode::UnknownMethod, "unknown method").encode(),
                ))
                .await
            }
        }
    }
}

type DevSlot = Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>;

/// Connector that fails `fail_first` times, then spawns `basic_device` on a fresh duplex.
fn scripted_connector(
    fail_first: u32,
    clock: DevClock,
    seen: Arc<Mutex<Vec<u16>>>,
    answer_info: bool,
    slot: DevSlot,
) -> Arc<FnConnector> {
    let attempts = Arc::new(AtomicU32::new(0));
    Arc::new(FnConnector::new("fake://dev", move || {
        let n = attempts.fetch_add(1, Ordering::SeqCst);
        let clock = clock.clone();
        let seen = seen.clone();
        let slot = slot.clone();
        Box::pin(async move {
            if n < fail_first {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no device"));
            }
            let (a, b) = tokio::io::duplex(64 * 1024);
            let task = tokio::spawn(basic_device(b, clock, seen, answer_info));
            *slot.lock().unwrap() = Some(task);
            Ok(Box::new(a) as BoxTransport)
        })
    }))
}

async fn wait_generation(link: &m80_link::LinkHandle, gen: u64) -> Arc<m80_link::LinkInfo> {
    let mut rx = link.watch_state();
    let st = rx
        .wait_for(|s| matches!(s, LinkState::Linked(i) if i.generation >= gen))
        .await
        .unwrap()
        .clone();
    st.linked().unwrap().clone()
}

#[tokio::test(start_paused = true)]
async fn supervisor_backs_off_then_links() {
    let clock = DevClock::new(1000, 5);
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    let conn = scripted_connector(3, clock, seen.clone(), true, slot);
    let (link, _incoming) = Link::spawn(conn, LinkConfig::default());
    let h = link.handle();

    let mut rx = h.watch_state();
    let mut delays = vec![];
    loop {
        let st = rx.borrow_and_update().clone();
        match st {
            LinkState::Waiting { retry_in, .. } => delays.push(retry_in),
            LinkState::Linked(_) => break,
            _ => {}
        }
        rx.changed().await.unwrap();
    }
    assert_eq!(
        delays,
        vec![
            Duration::from_millis(250),
            Duration::from_millis(500),
            Duration::from_millis(1000)
        ]
    );
    let info = h.wait_linked().await.unwrap();
    assert_eq!(info.generation, 1);
    assert_eq!(info.boot_id, Some(5));
    assert_eq!(info.device.fw, "fake");
    assert_eq!(info.info.as_ref().unwrap().brightness, 50);
    assert_eq!(h.endpoint(), "fake://dev");
    assert_eq!(
        &seen.lock().unwrap()[..2],
        &[control::method::HELLO, control::method::INFO]
    );
    link.shutdown().await;
    assert_eq!(h.state(), LinkState::Stopped);
    assert_eq!(h.call(&Ping(None)).await, Err(LinkError::NotLinked));
}

#[tokio::test(start_paused = true)]
async fn supervisor_reconnects_after_transport_loss() {
    let clock = DevClock::new(1000, 5);
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    let conn = scripted_connector(0, clock, seen.clone(), true, slot.clone());
    let (link, _incoming) = Link::spawn(conn, LinkConfig::default());
    let h = link.handle();
    wait_generation(&h, 1).await;
    // Kill the device task: its duplex end drops, the host sees EOF.
    slot.lock().unwrap().take().unwrap().abort();
    let info = wait_generation(&h, 2).await;
    assert_eq!(info.generation, 2);
    let hellos = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|m| **m == control::method::HELLO)
        .count();
    assert_eq!(hellos, 2);
    link.shutdown().await;
}

// Was `supervisor_detects_in_place_restart_via_uptime`: the v1 clarifications replace the uptime
// heuristic with `boot_id` ("Hosts must not infer restarts from uptime").
#[tokio::test(start_paused = true)]
async fn supervisor_detects_in_place_restart_via_boot_id() {
    let clock = DevClock::new(50_000, 0x1111);
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    let conn = scripted_connector(0, clock.clone(), seen.clone(), true, slot);
    let cfg = LinkConfig {
        keepalive: Some(Duration::from_secs(5)),
        ..LinkConfig::default()
    };
    let (link, _incoming) = Link::spawn(conn, cfg);
    let h = link.handle();
    wait_generation(&h, 1).await;
    clock.uptime.store(60_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(6)).await; // one keepalive, same boot
    assert_eq!(h.state().linked().unwrap().generation, 1);
    assert_eq!(h.device_info().unwrap().uptime_ms, 60_000);
    // Uptime going backwards is NOT a restart while boot_id stays the same.
    clock.uptime.store(1_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(11)).await; // two more keepalives
    assert_eq!(h.state().linked().unwrap().generation, 1);
    assert_eq!(h.device_info().unwrap().uptime_ms, 1_000);
    // A new boot_id is (device rebooted without dropping the transport).
    clock.boot.store(0x2222, Ordering::SeqCst);
    let info = wait_generation(&h, 2).await;
    assert_eq!(info.generation, 2);
    assert_eq!(info.boot_id, Some(0x2222));
    let hellos = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|m| **m == control::method::HELLO)
        .count();
    assert_eq!(hellos, 2, "re-handshake on the same transport");
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn device_without_boot_id_is_never_restarted_by_uptime() {
    let clock = DevClock::new(90_000, 0); // reports no boot_id
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    let conn = scripted_connector(0, clock.clone(), seen.clone(), true, slot);
    let cfg = LinkConfig {
        keepalive: Some(Duration::from_secs(5)),
        ..LinkConfig::default()
    };
    let (link, _incoming) = Link::spawn(conn, cfg);
    let h = link.handle();
    assert_eq!(wait_generation(&h, 1).await.boot_id, None);
    clock.uptime.store(10, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(h.state().linked().unwrap().generation, 1);
    let infos = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|m| **m == control::method::INFO)
        .count();
    assert!(infos >= 12, "keepalive INFO keeps going: {infos}");
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn boot_id_appearing_later_is_adopted_not_a_restart() {
    // HELLO without boot_id, INFO with one (a firmware that only added it to INFO).
    let clock = DevClock::new(1_000, 0);
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    let conn = scripted_connector(0, clock.clone(), seen.clone(), true, slot);
    let cfg = LinkConfig {
        keepalive: Some(Duration::from_secs(5)),
        ..LinkConfig::default()
    };
    let (link, _incoming) = Link::spawn(conn, cfg);
    let h = link.handle();
    wait_generation(&h, 1).await;
    clock.boot.store(9, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(11)).await;
    assert_eq!(h.state().linked().unwrap().generation, 1, "first sighting");
    clock.boot.store(10, Ordering::SeqCst);
    wait_generation(&h, 2).await;
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn supervisor_falls_back_to_ping_without_info() {
    let clock = DevClock::new(0, 3);
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    let conn = scripted_connector(0, clock, seen.clone(), false, slot);
    let cfg = LinkConfig {
        keepalive: Some(Duration::from_secs(5)),
        ..LinkConfig::default()
    };
    let (link, _incoming) = Link::spawn(conn, cfg);
    let h = link.handle();
    let info = wait_generation(&h, 1).await;
    assert!(info.info.is_none());
    tokio::time::sleep(Duration::from_secs(11)).await;
    let pings = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|m| **m == control::method::PING)
        .count();
    assert_eq!(pings, 2);
    assert_eq!(h.state().linked().unwrap().generation, 1);
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn supervisor_drops_unresponsive_device() {
    // Device answers HELLO and the first INFO, then goes silent; keepalive must time out and the
    // supervisor must reconnect (to a fresh, responsive device).
    let conns = Arc::new(AtomicU32::new(0));
    let c2 = conns.clone();
    let conn = Arc::new(FnConnector::new("fake://silent", move || {
        let n = c2.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let (a, b) = tokio::io::duplex(64 * 1024);
            tokio::spawn(async move {
                let mut dev = Fake::new(b);
                let mut answered = 0;
                while let Some(f) = dev.recv().await {
                    if n == 0 && answered >= 2 {
                        continue; // silent
                    }
                    answered += 1;
                    match f.method {
                        control::method::HELLO => dev.reply(&f, hello_rsp(4096, 1).encode()).await,
                        control::method::INFO => dev.reply(&f, info(10).encode()).await,
                        _ => dev.reply(&f, f.payload.clone()).await,
                    }
                }
            });
            Ok(Box::new(a) as BoxTransport)
        })
    }));
    let cfg = LinkConfig {
        keepalive: Some(Duration::from_secs(5)),
        ..LinkConfig::default()
    };
    let (link, _incoming) = Link::spawn(conn, cfg);
    let h = link.handle();
    wait_generation(&h, 1).await;
    let info = wait_generation(&h, 2).await;
    assert_eq!(info.generation, 2);
    assert_eq!(conns.load(Ordering::SeqCst), 2);
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn supervisor_forwards_device_requests_across_sessions() {
    let devio: Arc<Mutex<Option<DuplexStream>>> = Default::default();
    let d2 = devio.clone();
    let conn = Arc::new(FnConnector::new("fake://req", move || {
        let d2 = d2.clone();
        Box::pin(async move {
            let (a, b) = tokio::io::duplex(64 * 1024);
            *d2.lock().unwrap() = Some(b);
            Ok(Box::new(a) as BoxTransport)
        })
    }));
    let (link, mut incoming) = Link::spawn(
        conn,
        LinkConfig {
            keepalive: None,
            ..LinkConfig::default()
        },
    );
    let h = link.handle();
    tokio::task::yield_now().await;
    let io = loop {
        if let Some(io) = devio.lock().unwrap().take() {
            break io;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    };
    let mut dev = Fake::new(io);
    answer_hello(&mut dev, &hello_rsp(4096, 1)).await;
    let r = dev.recv().await.unwrap(); // INFO
    dev.send(Frame::new(
        r.chan,
        Kind::Err,
        r.seq,
        r.method,
        ErrPayload::new(ErrorCode::UnknownMethod, "").encode(),
    ))
    .await;
    h.wait_linked().await.unwrap();
    let sub = Subscribe {
        interval_ms: 250,
        keys: Some(vec!["cpu".into()]),
    };
    dev.send(Frame::new(
        chan::SYSTEM,
        Kind::Req,
        1,
        system::method::SUBSCRIBE,
        sub.encode(),
    ))
    .await;
    let req = incoming.recv().await.unwrap();
    assert_eq!(req.decode::<Subscribe>().unwrap(), sub);
    req.respond(&Ack {}).await;
    assert_eq!(dev.recv().await.unwrap().kind, Kind::Rsp);
    link.shutdown().await;
}

// Replaces the `restart_detector` unit test of the removed uptime heuristic (`RestartDetector`).
#[test]
fn boot_id_tracker() {
    use m80_link::BootIdTracker;
    let mut t = BootIdTracker::new(Some(7));
    assert!(!t.observe(Some(7)));
    assert!(!t.observe(None), "a reply without boot_id says nothing");
    assert!(t.observe(Some(8)));
    let mut t = BootIdTracker::new(None);
    assert!(!t.observe(None));
    assert!(!t.observe(Some(3)), "first sighting establishes it");
    assert_eq!(t.boot_id(), Some(3));
    assert!(t.observe(Some(4)));
}

#[tokio::test(start_paused = true)]
async fn slow_device_clock_does_not_cause_false_restarts() {
    let clock = DevClock::new(0, 0xB007);
    let seen = Arc::new(Mutex::new(vec![]));
    let slot: DevSlot = Default::default();
    // Device clock at 0.3x real time, like a slow emulator.
    let u2 = clock.uptime.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            u2.fetch_add(30, Ordering::SeqCst);
        }
    });
    let conn = scripted_connector(0, clock.clone(), seen.clone(), true, slot);
    let cfg = LinkConfig {
        keepalive: Some(Duration::from_secs(5)),
        ..LinkConfig::default()
    };
    let (link, _incoming) = Link::spawn(conn, cfg);
    let h = link.handle();
    wait_generation(&h, 1).await;
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert_eq!(h.state().linked().unwrap().generation, 1);
    // A real reboot (new boot_id; uptime reset too) is detected.
    clock.uptime.store(0, Ordering::SeqCst);
    clock.boot.store(0xB008, Ordering::SeqCst);
    wait_generation(&h, 2).await;
    link.shutdown().await;
}
