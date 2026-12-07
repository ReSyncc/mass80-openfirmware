//! A stop during the service's start-up work is not held up by it: `Service::shutdown` (which the real binary awaits
//! before it writes its exit record and releases its lock, after `service.stop` closed the socket) returns without
//! waiting for a feature's start-up processing — here the imaging feature's starter wallpapers, ≈0.5 s on the
//! blocking pool in a debug build. The real feature set with the test environments (inert `fw`, private stores), a
//! link that never comes up, real clock. One test in this binary: the starters are processed once per process.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use m80_link::FnConnector;
use m80_sim::{Sim, SimConfig};
use m80d::features::imaging::ImagingFeature;
use m80d::Extensions;

#[tokio::test]
async fn a_stop_during_start_up_work_does_not_wait_for_it() {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let connector = Arc::new(FnConnector::new("fake://none", || {
        Box::pin(async {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no device",
            ))
        })
    }));
    let t = start_with_ext(
        sim,
        connector,
        base_config(store.path()),
        sd,
        store,
        Extensions::default(),
    );
    let h = t.h.clone();
    let imaging = h.feature::<ImagingFeature>().expect("the imaging feature");
    // stopped at once, while the starters are being processed
    let t0 = Instant::now();
    tokio::time::timeout(Duration::from_secs(30), t.shutdown())
        .await
        .expect("the service shut down");
    let took = t0.elapsed();
    let ready = tokio::time::timeout(Duration::ZERO, imaging.ready())
        .await
        .is_ok();
    assert!(
        !ready,
        "the shutdown ({took:?}) waited for the imaging feature's start-up processing"
    );
    assert!(took < Duration::from_secs(5), "{took:?}");
}
