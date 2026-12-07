//! `WaitCause` (`docs/contracts/lifecycle/README.md` "The link reporter"): while it waits, the supervisor
//! keeps why: the connector's error kind (no device, a busy port, a refused port), an incompatible device,
//! or anything else. Connectors are `FnConnector`s returning `io::Error`s of each kind, or a scripted device
//! on an in-memory duplex. Paused clock.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_link::supervisor::WaitCause;
use m80_link::{
    BoxTransport, FnConnector, IncomingRequest, Link, LinkConfig, LinkHandle, LinkState, Session,
    SessionConfig, SessionHandle,
};
use m80_proto::chan::control::{self, HelloRsp, Info};
use m80_proto::msg::{Bytes, ErrorCode};
use tokio::sync::{broadcast, mpsc};

type MakeError = Arc<dyn Fn() -> io::Error + Send + Sync>;

#[derive(Clone)]
enum Mode {
    /// `connect` fails with this error.
    Fail(MakeError),
    /// A device answering HELLO with this protocol major and frame limit.
    Device { proto: u32, max_frame: u32 },
}

fn fail(f: impl Fn() -> io::Error + Send + Sync + 'static) -> Mode {
    Mode::Fail(Arc::new(f))
}

fn kind(k: io::ErrorKind, msg: &'static str) -> Mode {
    fail(move || io::Error::new(k, msg))
}

fn good() -> Mode {
    Mode::Device {
        proto: 1,
        max_frame: 4096,
    }
}

#[derive(Clone, Default)]
struct Dev {
    mode: Arc<Mutex<Option<Mode>>>,
    /// The device end of the current session.
    session: Arc<Mutex<Option<SessionHandle>>>,
}

impl Dev {
    fn new(mode: Mode) -> Dev {
        let d = Dev::default();
        d.set(mode);
        d
    }

    fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = Some(mode);
    }

    /// Closes the device's end of the session (the cable is pulled).
    fn drop_session(&self) {
        if let Some(s) = self.session.lock().unwrap().take() {
            s.close();
        }
    }

    fn connector(&self) -> Arc<FnConnector> {
        let dev = self.clone();
        Arc::new(FnConnector::new("fake://dev", move || {
            let dev = dev.clone();
            Box::pin(async move {
                let mode = dev.mode.lock().unwrap().clone().unwrap();
                match mode {
                    Mode::Fail(e) => Err(e()),
                    Mode::Device { proto, max_frame } => {
                        let (a, b) = tokio::io::duplex(64 * 1024);
                        let (in_tx, in_rx) = mpsc::channel(8);
                        let (ev_tx, _) = broadcast::channel(8);
                        let s = Session::spawn(b, SessionConfig::default(), in_tx, ev_tx);
                        *dev.session.lock().unwrap() = Some(s);
                        tokio::spawn(serve(in_rx, proto, max_frame));
                        Ok(Box::new(a) as BoxTransport)
                    }
                }
            })
        }))
    }
}

/// Answers HELLO (with `proto` and `max_frame`), INFO and PING.
async fn serve(mut incoming: mpsc::Receiver<IncomingRequest>, proto: u32, max_frame: u32) {
    while let Some(req) = incoming.recv().await {
        match (req.chan, req.method) {
            (0, control::method::HELLO) => {
                req.respond(&HelloRsp {
                    proto,
                    fw: "fake".into(),
                    fw_ver: "9.9".into(),
                    device_id: Bytes(vec![1, 2, 3, 4, 5, 6]),
                    max_frame,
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

/// Waits until the link waits at `attempt` with `want` as the cause (read right when the state is seen).
async fn wait_for_cause(h: &LinkHandle, attempt: u32, want: WaitCause) {
    let mut rx = h.watch_state();
    let found = tokio::time::timeout(Duration::from_secs(600), async {
        loop {
            if matches!(*rx.borrow_and_update(), LinkState::Waiting { attempt: a, .. } if a == attempt)
                && h.wait_cause().as_ref() == Some(&want)
            {
                return;
            }
            rx.changed().await.unwrap();
        }
    })
    .await;
    assert!(
        found.is_ok(),
        "never waited at attempt {attempt} for {want:?}"
    );
}

/// The cause of the first `Waiting` state.
async fn first_wait(h: &LinkHandle) -> WaitCause {
    let mut rx = h.watch_state();
    rx.wait_for(|s| matches!(s, LinkState::Waiting { .. }))
        .await
        .unwrap();
    h.wait_cause().expect("a cause while waiting")
}

async fn linked(h: &LinkHandle) {
    let mut rx = h.watch_state();
    rx.wait_for(|s| matches!(s, LinkState::Linked(_)))
        .await
        .unwrap();
}

async fn cause_of(mode: Mode) -> WaitCause {
    let dev = Dev::new(mode);
    let (link, _incoming) = Link::spawn(dev.connector(), LinkConfig::default());
    let h = link.handle();
    let c = first_wait(&h).await;
    link.shutdown().await;
    assert_eq!(h.wait_cause(), None, "stopped: not waiting");
    assert_eq!(*h.watch_wait_cause().borrow(), None);
    c
}

#[tokio::test(start_paused = true)]
async fn connect_errors_by_kind() {
    use io::ErrorKind as K;
    let no_device = "no USB serial device 303a:4001 \"m80 open firmware\"";
    assert_eq!(
        cause_of(kind(K::NotFound, no_device)).await,
        WaitCause::NoDevice
    );
    assert_eq!(
        cause_of(kind(K::ResourceBusy, "Resource busy")).await,
        WaitCause::PortBusy
    );
    assert_eq!(
        cause_of(kind(K::PermissionDenied, "Permission denied")).await,
        WaitCause::PortDenied
    );
    for (k, msg) in [
        (K::ConnectionRefused, "simulated device is offline"),
        (K::TimedOut, "timed out"),
        (K::Other, "something else"),
    ] {
        assert_eq!(cause_of(kind(k, msg)).await, WaitCause::Other, "{k:?}");
    }
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn unix_errnos() {
    // EBUSY, EACCES and EPERM have these numbers on macOS and Linux.
    let errno = |n| fail(move || io::Error::from_raw_os_error(n));
    assert_eq!(cause_of(errno(16)).await, WaitCause::PortBusy, "EBUSY");
    assert_eq!(cause_of(errno(13)).await, WaitCause::PortDenied, "EACCES");
    assert_eq!(cause_of(errno(1)).await, WaitCause::PortDenied, "EPERM");
    assert_eq!(cause_of(errno(2)).await, WaitCause::NoDevice, "ENOENT");
}

#[cfg(windows)]
#[tokio::test(start_paused = true)]
async fn windows_raw_os_errors() {
    let raw = |n| fail(move || io::Error::from_raw_os_error(n));
    assert_eq!(
        cause_of(raw(5)).await,
        WaitCause::PortBusy,
        "ERROR_ACCESS_DENIED"
    );
    assert_eq!(
        cause_of(raw(32)).await,
        WaitCause::PortBusy,
        "ERROR_SHARING_VIOLATION"
    );
    assert_eq!(
        cause_of(raw(2)).await,
        WaitCause::NoDevice,
        "ERROR_FILE_NOT_FOUND"
    );
}

/// What the serial connector returns for a port another program holds: serialport's `NoDevice` (EBUSY, or a
/// held lock) wrapped in `io::Error::other`.
#[cfg(all(unix, feature = "serial"))]
#[tokio::test(start_paused = true)]
async fn the_serial_connectors_busy_port() {
    let serial = |k: tokio_serial::ErrorKind, msg: &'static str| {
        fail(move || io::Error::other(tokio_serial::Error::new(k, msg)))
    };
    assert_eq!(
        cause_of(serial(
            tokio_serial::ErrorKind::NoDevice,
            "Device or resource busy"
        ))
        .await,
        WaitCause::PortBusy
    );
    assert_eq!(
        cause_of(serial(
            tokio_serial::ErrorKind::Io(io::ErrorKind::PermissionDenied),
            "Permission denied"
        ))
        .await,
        WaitCause::PortDenied
    );
}

#[tokio::test(start_paused = true)]
async fn incompatible_devices() {
    assert_eq!(
        cause_of(Mode::Device {
            proto: 2,
            max_frame: 4096
        })
        .await,
        WaitCause::Incompatible {
            device_proto: Some(2),
            message: "device speaks protocol 2 (host supports 1)".into()
        }
    );
    match cause_of(Mode::Device {
        proto: 1,
        max_frame: 128,
    })
    .await
    {
        WaitCause::Incompatible {
            device_proto: None,
            message,
        } => assert!(message.contains("max_frame 128"), "{message}"),
        other => panic!("{other:?}"),
    }
}

/// None while linked; a lost session is `Other`; at every `Waiting` the cause is already known.
#[tokio::test(start_paused = true)]
async fn the_cause_follows_the_link() {
    let dev = Dev::new(kind(io::ErrorKind::ResourceBusy, "Resource busy"));
    let (link, _incoming) = Link::spawn(dev.connector(), LinkConfig::default());
    let h = link.handle();
    let seen = Arc::new(Mutex::new(Vec::<(u32, WaitCause)>::new()));
    let rec = seen.clone();
    let mut states = h.watch_state();
    let wh = h.clone();
    let watcher = tokio::spawn(async move {
        loop {
            let waiting = match &*states.borrow_and_update() {
                LinkState::Waiting { attempt, .. } => Some(*attempt),
                LinkState::Stopped => break,
                _ => None,
            };
            if let Some(attempt) = waiting {
                let c = wh.wait_cause().expect("Waiting without a cause");
                let mut v = rec.lock().unwrap();
                if v.last() != Some(&(attempt, c.clone())) {
                    v.push((attempt, c));
                }
            }
            if states.changed().await.is_err() {
                break;
            }
        }
    });

    wait_for_cause(&h, 1, WaitCause::PortBusy).await;
    wait_for_cause(&h, 2, WaitCause::PortBusy).await;
    dev.set(good());
    linked(&h).await;
    assert_eq!(h.wait_cause(), None);
    assert_eq!(*h.watch_wait_cause().borrow(), None);

    // The session is lost (Other), then the device is gone (NoDevice).
    dev.set(kind(io::ErrorKind::NotFound, "no USB serial device"));
    dev.drop_session();
    wait_for_cause(&h, 1, WaitCause::Other).await;
    wait_for_cause(&h, 1, WaitCause::NoDevice).await;
    link.shutdown().await;
    watcher.await.unwrap();
    assert_eq!(h.wait_cause(), None);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            (1, WaitCause::PortBusy),
            (2, WaitCause::PortBusy),
            (1, WaitCause::Other),
            (1, WaitCause::NoDevice),
        ]
    );
}
