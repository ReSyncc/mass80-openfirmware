//! Live smoke test of the real macOS idle source: only reads values (HID idle time, display
//! sleep, session lock) and starts the sleep/wake notification thread. Skipped unless
//! `M80_LIVE_IDLE=1` (it depends on the machine and its window-server session):
//!
//! ```sh
//! M80_LIVE_IDLE=1 cargo test --test power_live -- --nocapture
//! ```

#[cfg(target_os = "macos")]
#[test]
fn live_macos_idle_source_reads_values() {
    use std::time::{Duration, Instant};

    use m80d::features::power::idle::{self, macos};

    if std::env::var("M80_LIVE_IDLE").as_deref() != Ok("1") {
        eprintln!("skipped: set M80_LIVE_IDLE=1 to read the real idle source");
        return;
    }
    let mut src = idle::platform().expect("macOS has an idle source");
    assert_eq!(src.name(), "macos");
    let caps = src.caps();
    assert!(caps.suspend_events && !caps.display_events && !caps.lock_events);

    let a = src.sample();
    std::thread::sleep(Duration::from_millis(1500));
    let b = src.sample();
    eprintln!("sample 1: {a:?}\nsample 2: {b:?}");
    // Idle time is plausible and moves forward with the clock unless there was input meanwhile.
    assert!(a.idle < Duration::from_secs(400 * 24 * 3600), "{a:?}");
    assert!(
        b.idle >= a.idle + Duration::from_millis(1000) || b.idle < Duration::from_millis(1600),
        "{a:?} then {b:?}"
    );
    // The safe wrappers are usable on their own.
    let _ = (
        macos::displays_asleep(),
        macos::session_locked(),
        macos::hid_idle(),
    );

    // Cost of one sample (what the feature pays at most once per second): the HID idle time on
    // every sample, display + lock state when there was input or every few seconds.
    let n = 200;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(src.sample());
    }
    let per = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..20 {
        std::hint::black_box((macos::displays_asleep(), macos::session_locked()));
    }
    let full = t.elapsed() / 20;
    eprintln!("one sample: {per:?}; display + lock read: {full:?}");
    assert!(per < Duration::from_millis(20), "{per:?} per sample");
    assert!(
        full < Duration::from_millis(50),
        "{full:?} per display/lock read"
    );

    // The notification thread starts (registration only; nothing is waited for).
    let ev = src.events().expect("event stream");
    assert!(src.events().is_none(), "taken once");
    drop(ev);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn live_macos_idle_source_reads_values() {
    eprintln!("skipped: not macOS");
}
