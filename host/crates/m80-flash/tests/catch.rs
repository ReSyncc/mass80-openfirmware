//! README "The route into the ROM downloader", the catch (`tools/hw/hw_catch.py`): the pure state machine over the
//! port listing, and the driver over `FakePorts` and `FakeClock` — unplug detection with the key-matrix controller,
//! ≤ 20 ms polling, open at first sight and once, the lost race, never appeared, the failed sync, two consoles, K5,
//! cancel in each wait, a failing enumeration, the reset latency.
mod common;

use common::*;
use m80_flash::catch::{
    catch_once, catch_once_checked, plugged, Catch, CatchEvent, CatchOutcome, Ended, Phase, Step,
};
use m80_flash::fake::{self, FakeChip, FakeClock, FakeConnector, FakePorts, Fault};
use m80_flash::ports::PortEntry;
use m80_flash::timeouts;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const PATH: &str = "/dev/cu.usbmodem21401";
const SERIAL: &str = "A0:B1:C2:d4:e5:f6";

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

// ---- the state machine ------------------------------------------------------------------------------------------

fn step(m: &mut Catch, t: Instant, l: &[PortEntry]) -> (Step, Vec<CatchEvent>) {
    let mut ev = vec![];
    let s = m.step(t, Ok(l), false, &mut |e| ev.push(e));
    (s, ev)
}

#[test]
fn the_machine_waits_for_unplug_then_polls_every_20_ms_and_opens_at_first_sight() {
    let t0 = Instant::now();
    let mut m = Catch::new(t0, None);
    let keyboard = [fake::link_entry(PATH), fake::controller_entry()];
    let (s, ev) = step(&mut m, t0, &keyboard);
    assert_eq!(ev, [CatchEvent::WaitingUnplug]);
    assert_eq!(s, Step::PollAt(t0 + timeouts::UNPLUG_POLL));
    // only the key-matrix controller left (the screen module already off the bus): still plugged
    let (s, ev) = step(&mut m, t0 + ms(100), &[fake::controller_entry()]);
    assert!(ev.is_empty());
    assert_eq!(s, Step::PollAt(t0 + ms(200)));
    assert_eq!(m.phase(), Phase::Unplug);
    let (s, ev) = step(&mut m, t0 + ms(200), &[]);
    assert_eq!(ev, [CatchEvent::Gone, CatchEvent::WaitingPlug]);
    assert_eq!(s, Step::PollAt(t0 + ms(220)));
    assert_eq!(m.phase(), Phase::PlugIn);
    // the controller back, no console yet: keep polling; the next poll is due 20 ms after this one began
    let (s, _) = step(&mut m, t0 + ms(220), &[fake::controller_entry()]);
    assert_eq!(s, Step::PollAt(t0 + ms(240)));
    // the console: open it at once, the path from this listing
    let console = fake::console_entry(PATH, Some(SERIAL));
    let (s, ev) = step(
        &mut m,
        t0 + ms(240),
        &[fake::controller_entry(), console.clone()],
    );
    assert_eq!(ev, [CatchEvent::Appeared { path: PATH.into() }]);
    assert_eq!(s, Step::Open(console));
}

#[test]
fn the_machine_times_out_refuses_two_consoles_and_checks_k5() {
    let t0 = Instant::now();
    // still plugged after 120 s
    let mut m = Catch::new(t0, None);
    let kb = [fake::controller_entry()];
    assert!(matches!(
        step(&mut m, t0 + ms(119_900), &kb).0,
        Step::PollAt(_)
    ));
    assert_eq!(
        step(&mut m, t0 + timeouts::UNPLUG, &kb).0,
        Step::Ended(Ended::StillPlugged)
    );
    // never appeared within 60 s of "Plug it in"
    let mut m = Catch::new(t0, None);
    step(&mut m, t0, &[]);
    assert!(matches!(
        step(&mut m, t0 + ms(59_990), &[]).0,
        Step::PollAt(_)
    ));
    assert_eq!(
        step(&mut m, t0 + timeouts::PLUG_IN, &[]).0,
        Step::Ended(Ended::NeverAppeared)
    );
    // two consoles
    let mut m = Catch::new(t0, None);
    step(&mut m, t0, &[]);
    let two = [
        fake::console_entry(PATH, None),
        fake::console_entry("/dev/cu.usbmodem1101", None),
    ];
    assert_eq!(
        step(&mut m, t0 + ms(20), &two).0,
        Step::Ended(Ended::TwoConsoles)
    );
    // K5: another MAC as the serial is not opened
    let mut m = Catch::new(t0, Some(MAC));
    step(&mut m, t0, &[]);
    match step(
        &mut m,
        t0 + ms(20),
        &[fake::console_entry(PATH, Some("0A:1B:2C:3D:4E:5F"))],
    )
    .0
    {
        Step::Ended(Ended::ConsoleOther(r)) => assert_eq!(r.kind, "console_other"),
        other => panic!("{other:?}"),
    }
    // the right MAC, or a serial that is not a MAC, is opened
    for serial in [Some(SERIAL), Some("USB-JTAG"), None] {
        let mut m = Catch::new(t0, Some(MAC));
        step(&mut m, t0, &[]);
        assert!(matches!(
            step(&mut m, t0 + ms(20), &[fake::console_entry(PATH, serial)]).0,
            Step::Open(_)
        ));
    }
}

#[test]
fn the_machine_treats_a_failed_listing_safely_and_stops_on_cancel() {
    let t0 = Instant::now();
    let err = std::io::Error::other("IOKit said no");
    let mut m = Catch::new(t0, None);
    let mut ev = vec![];
    // unplug: a failed listing cannot prove the keyboard is gone
    assert!(matches!(
        m.step(t0, Err(&err), false, &mut |e| ev.push(e)),
        Step::PollAt(_)
    ));
    assert_eq!(m.phase(), Phase::Unplug);
    assert_eq!(
        m.step(t0 + timeouts::UNPLUG, Err(&err), false, &mut |e| ev.push(e)),
        Step::Ended(Ended::StillPlugged)
    );
    // plug-in: it is "nothing yet"
    let mut m = Catch::new(t0, None);
    step(&mut m, t0, &[]);
    assert_eq!(
        m.step(t0 + ms(20), Err(&err), false, &mut |_| {}),
        Step::PollAt(t0 + ms(40))
    );
    // cancel in each phase
    for at_plug in [false, true] {
        let mut m = Catch::new(t0, None);
        if at_plug {
            step(&mut m, t0, &[]);
        }
        assert_eq!(
            m.step(t0 + ms(40), Ok(&[]), true, &mut |_| {}),
            Step::Ended(Ended::Cancelled)
        );
    }
    assert!(plugged(&[fake::link_entry(PATH)]));
    assert!(plugged(&[fake::controller_entry()]));
    assert!(!plugged(&[PortEntry {
        path: "/dev/cu.Bluetooth".into(),
        vid: None,
        pid: None,
        serial: None,
        product: None
    }]));
}

// ---- the driver ---------------------------------------------------------------------------------------------------

fn run(
    ports: &FakePorts,
    chip: &FakeChip,
    clock: &FakeClock,
    cancel_on: Option<CatchEvent>,
) -> (CatchOutcome, Vec<CatchEvent>) {
    let cancel = AtomicBool::new(false);
    let mut events = vec![];
    let out = catch_once(ports, &FakeConnector::new(chip), clock, &cancel, &mut |e| {
        if Some(&e) == cancel_on.as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
        events.push(e)
    });
    (out, events)
}

#[test]
fn the_catch_polls_at_most_every_20_ms_and_opens_once_at_first_sight() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.keyboard(PATH, Some(Duration::from_millis(2_350)));
    ports.chip_console(&chip, PATH, Duration::from_millis(7_013), Some(ms(1_100)));
    let (out, events) = run(&ports, &chip, &clock, None);
    assert!(matches!(out, CatchOutcome::Caught(_)), "{out:?}");
    assert_eq!(ports.opened(), [PATH], "opened once");
    let t = ports.listed_at();
    let plug: Vec<&Duration> = t.iter().filter(|&&x| x >= ms(2_400)).collect();
    assert!(
        plug.windows(2)
            .all(|w| *w[1] - *w[0] <= timeouts::CATCH_POLL_MAX),
        "≤ 20 ms between polls"
    );
    let unplug: Vec<&Duration> = t.iter().filter(|&&x| x < ms(2_400)).collect();
    assert!(unplug
        .windows(2)
        .all(|w| *w[1] - *w[0] == timeouts::UNPLUG_POLL));
    // seen at the first poll after it appeared, opened at that moment
    let seen = *t.last().unwrap();
    assert!(
        seen >= ms(7_013) && seen < ms(7_013) + timeouts::CATCH_POLL_MAX,
        "{seen:?}"
    );
    assert_eq!(
        clock.elapsed(),
        seen,
        "nothing waited between seeing it and the reset"
    );
    assert_eq!(events.last(), Some(&CatchEvent::ResetSent { after_ms: 0 }));
    assert_eq!(
        chip.calls(),
        ["connect"],
        "the catch only connects; the session goes on from there"
    );
}

#[test]
fn a_lost_race_never_appeared_sync_failed_two_consoles() {
    // the console gone before the reset reached it (the connector's Lost): a lost race, nothing changed
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[])
        .on_clock(&clock)
        .with(Fault::LostRace);
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(500), Some(ms(30)));
    let (out, _) = run(&ports, &chip, &clock, None);
    assert!(matches!(out, CatchOutcome::LostRace));
    assert_eq!(
        (out.reason_kind(), out.retryable()),
        (Some("catch_lost_race"), true)
    );
    // a console that is there for less than a poll: never seen; never appeared after 60 s
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(505), Some(ms(10)));
    let (out, _) = run(&ports, &chip, &clock, None);
    assert!(matches!(out, CatchOutcome::NeverAppeared));
    assert_eq!(out.reason_kind(), Some("catch_never_appeared"));
    assert!(clock.elapsed() >= timeouts::PLUG_IN);
    assert!(chip.calls().is_empty());
    // an open that fails (another program holds the port) is not a catch either
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(500), None);
    ports.hold(PATH);
    assert!(matches!(
        run(&ports, &chip, &clock, None).0,
        CatchOutcome::LostRace
    ));
    assert!(chip.calls().is_empty());
    // the reset went out but the chip did not answer the sync
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[])
        .on_clock(&clock)
        .with(Fault::NoSync);
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(500), None);
    let (out, _) = run(&ports, &chip, &clock, None);
    assert!(
        matches!(&out, CatchOutcome::SyncFailed(m) if m.starts_with("sync_failed")),
        "{out:?}"
    );
    assert_eq!(out.reason_kind(), Some("catch_sync_failed"));
    // two consoles: refused, nothing opened
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(500), None);
    ports.console("/dev/cu.usbmodem1101", None, ms(500), None);
    let (out, _) = run(&ports, &chip, &clock, None);
    assert!(matches!(out, CatchOutcome::TwoConsoles));
    assert_eq!(
        (out.reason_kind(), out.retryable()),
        (Some("two_consoles"), false)
    );
    assert!(ports.opened().is_empty());
}

#[test]
fn still_plugged_and_cancel_in_each_wait() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.keyboard(PATH, None);
    let (out, _) = run(&ports, &chip, &clock, None);
    assert!(matches!(out, CatchOutcome::StillPlugged));
    assert_eq!(out.reason_kind(), Some("catch_still_plugged"));
    assert!(clock.elapsed() >= timeouts::UNPLUG && clock.elapsed() < timeouts::UNPLUG + ms(200));
    for when in [CatchEvent::WaitingUnplug, CatchEvent::WaitingPlug] {
        let clock = FakeClock::new();
        let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
        let ports = FakePorts::new(&clock);
        ports.keyboard(PATH, Some(ms(1_000)));
        ports.chip_console(&chip, PATH, ms(5_000), None);
        let (out, events) = run(&ports, &chip, &clock, Some(when.clone()));
        assert!(matches!(out, CatchOutcome::Cancelled), "{when:?}: {out:?}");
        assert_eq!(out.reason_kind(), Some("cancelled"));
        assert_eq!(events.last(), Some(&when));
        assert!(
            clock.elapsed() < ms(1_200),
            "{when:?}: stopped at the next look"
        );
        assert!(ports.opened().is_empty() && chip.calls().is_empty());
    }
}

#[test]
fn k5_at_the_catch_opens_nothing_and_the_reset_latency_is_reported() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[])
        .on_clock(&clock)
        .with(Fault::ConsoleSerial(Some("0A:1B:2C:3D:4E:5F".into())));
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(500), None);
    let cancel = AtomicBool::new(false);
    let r = catch_once_checked(
        &ports,
        &FakeConnector::new(&chip),
        &clock,
        &cancel,
        Some(MAC),
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(r.kind, "console_other");
    assert!(ports.opened().is_empty() && chip.calls().is_empty());

    /// A connector whose reset reaches the console 216 ms after the open (the latency tools/hw measured).
    #[derive(Debug)]
    struct Slow(FakeConnector, FakeClock);
    impl m80_flash::Connector for Slow {
        fn connect(
            &self,
            p: Box<dyn m80_flash::ports::ConsolePort>,
        ) -> Result<Box<dyn m80_flash::Flasher>, m80_flash::FlashError> {
            self.connect_at(p).map(|(f, _)| f)
        }
        fn connect_at(
            &self,
            p: Box<dyn m80_flash::ports::ConsolePort>,
        ) -> Result<(Box<dyn m80_flash::Flasher>, Option<Instant>), m80_flash::FlashError> {
            self.1.advance(ms(216));
            let at = m80_flash::Clock::now(&self.1);
            self.1.advance(ms(300)); // the sync and the stub after it
            self.0.connect_at(p).map(|(f, _)| (f, Some(at)))
        }
    }
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.chip_console(&chip, PATH, ms(500), None);
    let mut events = vec![];
    let out = catch_once_checked(
        &ports,
        &Slow(FakeConnector::new(&chip), clock.clone()),
        &clock,
        &cancel,
        Some(MAC),
        &mut |e| events.push(e),
    )
    .unwrap();
    assert!(matches!(out, CatchOutcome::Caught(_)));
    assert_eq!(
        events.last(),
        Some(&CatchEvent::ResetSent { after_ms: 216 })
    );
}

#[test]
fn a_failing_enumeration_during_unplug_is_never_read_as_unplugged() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let ports = FakePorts::new(&clock);
    ports.keyboard(PATH, Some(ms(3_000)));
    ports.fail_listing(ms(1_000), ms(5_000)); // fails from 1 s to 6 s, the keyboard went at 3 s
    ports.chip_console(&chip, PATH, ms(8_000), None);
    let mut events = vec![];
    let cancel = AtomicBool::new(false);
    let out = catch_once(
        &ports,
        &FakeConnector::new(&chip),
        &clock,
        &cancel,
        &mut |e| events.push(e),
    );
    assert!(matches!(out, CatchOutcome::Caught(_)));
    let gone_at = ports
        .listed_at()
        .into_iter()
        .find(|&t| t >= ms(6_000))
        .unwrap();
    assert_eq!(gone_at, ms(6_000), "Gone only once a listing worked again");
    assert_eq!(
        events[..3],
        [
            CatchEvent::WaitingUnplug,
            CatchEvent::Gone,
            CatchEvent::WaitingPlug
        ]
    );
}
