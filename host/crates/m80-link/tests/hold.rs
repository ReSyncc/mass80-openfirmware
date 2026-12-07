//! Holding the link (`docs/contracts/fw-update/README.md` "Seams" FU-S2, owner fw-host): while a `LinkHold` exists the
//! supervisor opens no port (no connect attempt, a connect in flight abandoned, the backoff ended); a session that is
//! up stays usable until it ends or `close_session` ends it, then the state is `Waiting` with `WaitCause::Held` and
//! the error "held for a firmware update"; two holds keep it held until both are dropped; dropping the last one
//! connects at once. A scripted device on an in-memory duplex counts every connect; paused clock.

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_link::supervisor::{WaitCause, HELD_ERROR};
use m80_link::{
    BoxTransport, FnConnector, IncomingRequest, Link, LinkConfig, LinkHandle, LinkState, Session,
    SessionConfig, SessionHandle,
};
use m80_proto::chan::control::{self, HelloRsp, Info, InfoReq};
use m80_proto::msg::{Bytes, ErrorCode};
use tokio::sync::{broadcast, mpsc};
use tokio::time::timeout;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A device answering HELLO, INFO and PING.
    Device,
    /// No device on the bus (`NotFound`).
    Absent,
    /// The connect never returns (a port that hangs on open).
    Hang,
}

#[derive(Clone)]
struct Dev {
    mode: Arc<Mutex<Mode>>,
    /// Every call of the connector (a port opened or tried).
    connects: Arc<AtomicU32>,
    /// The device end of the current session.
    session: Arc<Mutex<Option<SessionHandle>>>,
}

impl Dev {
    fn new(mode: Mode) -> Dev {
        Dev {
            mode: Arc::new(Mutex::new(mode)),
            connects: Arc::new(AtomicU32::new(0)),
            session: Arc::new(Mutex::new(None)),
        }
    }

    fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    fn connects(&self) -> u32 {
        self.connects.load(Ordering::SeqCst)
    }

    /// The device end of the current session (None before the first).
    fn device_session(&self) -> Option<SessionHandle> {
        self.session.lock().unwrap().clone()
    }

    /// The keyboard drops USB: the device's end of the session closes.
    fn unplug(&self) {
        if let Some(s) = self.session.lock().unwrap().take() {
            s.close();
        }
    }

    fn connector(&self) -> Arc<FnConnector> {
        let dev = self.clone();
        Arc::new(FnConnector::new("fake://hold", move || {
            let dev = dev.clone();
            Box::pin(async move {
                dev.connects.fetch_add(1, Ordering::SeqCst);
                let mode = *dev.mode.lock().unwrap();
                match mode {
                    Mode::Absent => Err(io::Error::new(io::ErrorKind::NotFound, "no device")),
                    Mode::Hang => std::future::pending().await,
                    Mode::Device => {
                        let (a, b) = tokio::io::duplex(64 * 1024);
                        let (in_tx, in_rx) = mpsc::channel(8);
                        let (ev_tx, _) = broadcast::channel(8);
                        let s = Session::spawn(b, SessionConfig::default(), in_tx, ev_tx);
                        *dev.session.lock().unwrap() = Some(s);
                        tokio::spawn(serve(in_rx));
                        Ok(Box::new(a) as BoxTransport)
                    }
                }
            })
        }))
    }
}

async fn serve(mut incoming: mpsc::Receiver<IncomingRequest>) {
    while let Some(req) = incoming.recv().await {
        match (req.chan, req.method) {
            (0, control::method::HELLO) => {
                req.respond(&HelloRsp {
                    proto: 1,
                    fw: "m80fw".into(),
                    fw_ver: "0.2.0".into(),
                    device_id: Bytes(vec![0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6]),
                    max_frame: 4096,
                    caps: vec![],
                    boot_id: Some(7),
                })
                .await
            }
            (0, control::method::INFO) => {
                req.respond(&Info {
                    uptime_ms: 1,
                    boot_id: Some(7),
                    ..Info::default()
                })
                .await
            }
            (0, control::method::PING) => {
                let p = req.payload.clone();
                req.respond_raw(p).await
            }
            _ => req.error(ErrorCode::UnknownMethod, "unknown method").await,
        }
    }
}

fn config() -> LinkConfig {
    LinkConfig {
        backoff_initial: Duration::from_secs(2),
        backoff_max: Duration::from_secs(30),
        ..LinkConfig::default()
    }
}

fn spawn(dev: &Dev) -> Link {
    let (link, incoming) = Link::spawn(dev.connector(), config());
    // nobody serves device-initiated requests here
    drop(incoming);
    link
}

async fn until(h: &LinkHandle, what: &str, pred: impl Fn(&LinkState) -> bool) -> LinkState {
    let mut rx = h.watch_state();
    let s = timeout(Duration::from_secs(600), rx.wait_for(|s| pred(s)))
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
        .unwrap()
        .clone();
    s
}

async fn linked(h: &LinkHandle) {
    until(h, "linked", |s| matches!(s, LinkState::Linked(_))).await;
}

fn is_held(s: &LinkState) -> bool {
    matches!(s, LinkState::Waiting { error, .. } if error == HELD_ERROR)
}

async fn held(h: &LinkHandle) {
    until(h, "held", is_held).await;
    assert_eq!(h.wait_cause(), Some(WaitCause::Held));
}

#[tokio::test(start_paused = true)]
async fn no_connect_attempt_while_held_and_one_at_once_after() {
    let dev = Dev::new(Mode::Device);
    let link = spawn(&dev);
    let h = link.handle();
    linked(&h).await;
    assert_eq!(dev.connects(), 1);
    let hold = h.hold("a firmware update");
    assert!(h.is_held());
    // the keyboard drops USB (REBOOT into flash mode): the session ends, the supervisor waits held
    dev.unplug();
    held(&h).await;
    // the device is back on the bus, but nothing is opened however long the hold lasts
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(dev.connects(), 1, "no connect attempt while held");
    assert!(is_held(&h.state()));
    let released = tokio::time::Instant::now();
    drop(hold);
    linked(&h).await;
    assert_eq!(
        released.elapsed(),
        Duration::ZERO,
        "the connect loop resumes at once"
    );
    assert_eq!(dev.connects(), 2, "exactly one reconnect after the hold");
    assert!(!h.is_held());
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_session_that_is_up_stays_usable_while_held() {
    let dev = Dev::new(Mode::Device);
    let link = spawn(&dev);
    let h = link.handle();
    linked(&h).await;
    let hold = h.hold("a firmware update");
    for _ in 0..3 {
        let info = h.call(&InfoReq).await.unwrap();
        assert_eq!(info.boot_id, Some(7));
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
    assert!(
        matches!(h.state(), LinkState::Linked(_)),
        "held, still linked"
    );
    assert_eq!(dev.connects(), 1);
    drop(hold);
    assert!(
        matches!(h.state(), LinkState::Linked(_)),
        "dropping a hold changes nothing on a session that is up"
    );
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn close_session_ends_the_session_and_returns_once_its_port_is_closed() {
    let dev = Dev::new(Mode::Device);
    let link = spawn(&dev);
    let h = link.handle();
    linked(&h).await;
    let device_end = dev.device_session().unwrap();
    assert!(!device_end.is_closed());
    let hold = h.hold("a firmware update");
    timeout(Duration::from_secs(5), hold.close_session())
        .await
        .expect("close_session returns");
    // the host end of the transport is dropped: the device sees the end of the stream
    timeout(Duration::from_secs(1), device_end.closed())
        .await
        .expect("the port is closed");
    held(&h).await;
    assert!(h.session().is_none());
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(dev.connects(), 1, "closed for the hold: not reopened");
    // a second close while nothing is open returns at once
    timeout(Duration::from_millis(1), hold.close_session())
        .await
        .expect("nothing open");
    drop(hold);
    linked(&h).await;
    assert_eq!(dev.connects(), 2);
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn two_holds_keep_it_held_until_both_are_dropped() {
    let dev = Dev::new(Mode::Device);
    let link = spawn(&dev);
    let h = link.handle();
    linked(&h).await;
    let a = h.hold("first");
    let b = h.hold("second");
    assert_eq!(b.why(), "second");
    a.close_session().await;
    held(&h).await;
    drop(a);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(is_held(&h.state()), "still held by the second");
    assert_eq!(dev.connects(), 1);
    drop(b);
    linked(&h).await;
    assert_eq!(dev.connects(), 2);
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_hold_ends_the_backoff_and_reports_held() {
    let dev = Dev::new(Mode::Absent);
    let link = spawn(&dev);
    let h = link.handle();
    until(&h, "waiting (no device)", |s| {
        matches!(s, LinkState::Waiting { .. })
    })
    .await;
    assert_eq!(h.wait_cause(), Some(WaitCause::NoDevice));
    let tries = dev.connects();
    let hold = h.hold("a firmware update");
    held(&h).await;
    let mut causes = h.watch_wait_cause();
    assert_eq!(*causes.borrow_and_update(), Some(WaitCause::Held));
    dev.set(Mode::Device);
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert_eq!(dev.connects(), tries, "no attempt while held");
    drop(hold);
    linked(&h).await;
    assert_eq!(dev.connects(), tries + 1);
    assert_eq!(h.wait_cause(), None);
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_hold_abandons_a_connect_in_flight() {
    let dev = Dev::new(Mode::Hang);
    let mut cfg = config();
    cfg.connect_timeout = Duration::from_secs(3600);
    let (link, incoming) = Link::spawn(dev.connector(), cfg);
    drop(incoming);
    let h = link.handle();
    until(&h, "connecting", |s| {
        matches!(s, LinkState::Connecting { .. })
    })
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(dev.connects(), 1, "the connect hangs");
    let hold = h.hold("a firmware update");
    held(&h).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(dev.connects(), 1);
    dev.set(Mode::Device);
    drop(hold);
    linked(&h).await;
    assert_eq!(dev.connects(), 2);
    link.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_status_reads_held_for_a_firmware_update() {
    let dev = Dev::new(Mode::Device);
    let link = spawn(&dev);
    let h = link.handle();
    linked(&h).await;
    let hold = h.hold("a firmware update");
    hold.close_session().await;
    match until(&h, "held", is_held).await {
        LinkState::Waiting {
            error, retry_in, ..
        } => {
            assert_eq!(error, "held for a firmware update");
            assert_eq!(retry_in, Duration::ZERO);
        }
        other => panic!("{other:?}"),
    }
    drop(hold);
    link.shutdown().await;
}
