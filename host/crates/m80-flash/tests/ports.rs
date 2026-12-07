//! README "Port ownership and the same-name hazard" P3, P4, P6 and K5: the console is identified by the listing at
//! the moment of opening, opened once, and the bus is listed again before every operation of the session; the
//! console's name being another device's now, a second console, a failed listing, a port another program holds.
mod common;

use common::*;
use m80_flash::fake::{self, FakeChip, FakeClock, FakeConnector, FakePorts};
use m80_flash::ports::{
    check_console_serial, connect_console, open_checked, open_error_kind, recheck, serial_listing,
    PortEntry, PortWorld,
};
use m80_flash::{FlashError, Session, Stop};
use std::sync::Arc;
use std::time::Duration;

const PATH: &str = "/dev/cu.usbmodem21401";
const SERIAL: &str = "A0:B1:C2:d4:e5:f6";

/// A bus with the chip's console at PATH, and a session on it through the guarded connector.
fn guarded_session(chip: &FakeChip, bus: &Arc<FakePorts>, clock: &FakeClock) -> Session {
    let entry = bus
        .list()
        .unwrap()
        .into_iter()
        .find(|e| e.is_console())
        .unwrap();
    let conn = FakeConnector::on_bus(chip, bus.clone());
    let (flasher, at) = connect_console(bus.as_ref(), &conn, &entry, Some(MAC)).unwrap();
    Session::start(flasher, clock, at.unwrap()).unwrap()
}

fn world(clock: &FakeClock) -> (FakeChip, Arc<FakePorts>) {
    let chip = FakeChip::unit(MAC, &image("0.2.0", 1).0).on_clock(clock);
    let bus = Arc::new(FakePorts::new(clock));
    bus.chip_console(&chip, PATH, Duration::ZERO, None);
    (chip, bus)
}

#[test]
fn the_session_lists_the_bus_again_before_every_operation() {
    let clock = FakeClock::new();
    let (chip, bus) = world(&clock);
    let image = checked("0.3.0", 2);
    let n0 = bus.listed_at().len();
    let mut s = guarded_session(&chip, &bus, &clock);
    s.check(&expect(&chip), &image).unwrap();
    s.write(&image, &mut |_, _| {}).unwrap();
    s.verify(&image, &mut |_, _| {}).unwrap();
    s.hard_reset().unwrap();
    let device_calls = chip.calls().iter().filter(|c| *c != "connect").count();
    let listings = bus.listed_at().len() - n0;
    // the test's own listing (to pick the entry), open_checked's, then one before every flasher call
    assert_eq!(listings, 2 + device_calls, "{:?}", chip.calls());
    assert_eq!(bus.opened(), [PATH], "opened once");
}

#[test]
fn the_name_belonging_to_another_device_now_stops_the_session_before_the_write() {
    // macOS: the chip left the downloader and m80fw's link port took the console's name a second later
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &image("0.2.0", 3).0).on_clock(&clock);
    let bus = Arc::new(FakePorts::new(&clock));
    bus.chip_console(&chip, PATH, Duration::ZERO, Some(Duration::from_secs(10)));
    bus.show(fake::link_entry(PATH), Duration::from_secs(11), None);
    let image = checked("0.3.0", 4);
    let mut s = guarded_session(&chip, &bus, &clock);
    s.check(&expect(&chip), &image).unwrap();
    clock.advance(Duration::from_secs(12));
    let e = s.write(&image, &mut |_, _| {}).unwrap_err();
    assert!(
        matches!(&e, FlashError::Lost(m) if m.contains("303a:4001")),
        "{e}"
    );
    assert!(
        writes(&chip).is_empty(),
        "nothing went to the link port's name"
    );
    // the hard reset needs only its own console: refused too, nothing is sent to another device
    assert!(s.hard_reset().is_err());
    assert_ne!(chip.calls().last().unwrap(), "hard_reset");
}

#[test]
fn a_second_console_stops_the_session_but_not_the_hard_reset() {
    let clock = FakeClock::new();
    let (chip, bus) = world(&clock);
    let image = checked("0.3.0", 5);
    let mut s = guarded_session(&chip, &bus, &clock);
    bus.console("/dev/cu.usbmodem1101", None, clock.elapsed(), None);
    let e = s.check(&expect(&chip), &image).unwrap_err();
    assert_eq!(e.kinds(false), ["two_consoles"]);
    s.hard_reset().unwrap();
    assert_eq!(
        chip.calls().last().unwrap(),
        "hard_reset",
        "its own console is still there"
    );
}

#[test]
fn the_console_leaving_or_a_failed_listing_stops_the_session() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &image("0.2.0", 6).0).on_clock(&clock);
    let bus = Arc::new(FakePorts::new(&clock));
    bus.chip_console(&chip, PATH, Duration::ZERO, Some(Duration::from_secs(1)));
    let image = checked("0.3.0", 7);
    let mut s = guarded_session(&chip, &bus, &clock);
    clock.advance(Duration::from_secs(2));
    assert_eq!(
        s.check(&expect(&chip), &image).unwrap_err().kinds(false),
        ["lost"]
    );
    // a listing that fails is a stop, as tools/hw's require_console refuses when it cannot list
    let clock = FakeClock::new();
    let (chip, bus) = world(&clock);
    let mut s = guarded_session(&chip, &bus, &clock);
    bus.fail_listing(clock.elapsed(), Duration::from_secs(5));
    let e = s.check(&expect(&chip), &image).unwrap_err();
    assert!(
        matches!(e, Stop::Failed(FlashError::Lost(ref m)) if m.contains("cannot list")),
        "{e:?}"
    );
    assert!(chip
        .calls()
        .iter()
        .all(|c| c == "connect" || c == "watchdogs_off"));
}

#[test]
fn open_checked_k5_two_consoles_busy_gone() {
    let clock = FakeClock::new();
    let bus = FakePorts::new(&clock);
    let other = "0A:1B:2C:3D:4E:5F";
    bus.console(PATH, Some(other), Duration::ZERO, None);
    let entry = fake::console_entry(PATH, Some(other));
    // K5: another MAC as the serial: refused, nothing opened
    match open_checked(&bus, &entry, Some(MAC)) {
        Err(Stop::Refused(r)) => assert_eq!(kinds(&r), ["console_other"]),
        other => panic!("{other:?}"),
    }
    assert!(bus.opened().is_empty());
    // a link port is never opened
    assert!(open_checked(&bus, &fake::link_entry(PATH), None).is_err());
    assert!(bus.opened().is_empty());
    // two consoles
    let bus = FakePorts::new(&clock);
    bus.console(PATH, Some(SERIAL), Duration::ZERO, None);
    bus.console("/dev/cu.usbmodem1101", None, Duration::ZERO, None);
    match open_checked(&bus, &fake::console_entry(PATH, Some(SERIAL)), Some(MAC)) {
        Err(Stop::Refused(r)) => assert_eq!(kinds(&r), ["two_consoles"]),
        other => panic!("{other:?}"),
    }
    assert!(bus.opened().is_empty());
    // another program holds it
    let bus = FakePorts::new(&clock);
    bus.console(PATH, Some(SERIAL), Duration::ZERO, None);
    bus.hold(PATH);
    let e = open_checked(&bus, &fake::console_entry(PATH, Some(SERIAL)), Some(MAC)).unwrap_err();
    assert_eq!(e.kinds(false), ["port_busy"]);
    // gone since the listing the job made
    let bus = FakePorts::new(&clock);
    assert_eq!(
        open_checked(&bus, &fake::console_entry(PATH, Some(SERIAL)), Some(MAC))
            .unwrap_err()
            .kinds(false),
        ["lost"]
    );
    // another console at the name now (another serial): not the one listed
    let bus = FakePorts::new(&clock);
    bus.console(PATH, Some("USB-JTAG"), Duration::ZERO, None);
    assert_eq!(
        open_checked(&bus, &fake::console_entry(PATH, Some(SERIAL)), Some(MAC))
            .unwrap_err()
            .kinds(false),
        ["lost"]
    );
    let busy = std::io::Error::new(std::io::ErrorKind::ResourceBusy, "x");
    assert_eq!(open_error_kind(&busy), "port_busy");
    assert_eq!(open_error_kind(&std::io::Error::other("x")), "lost");
}

#[test]
fn k5_reads_the_serial_as_a_mac_or_skips() {
    let e = |s: Option<&str>| fake::console_entry(PATH, s);
    assert!(check_console_serial(&e(Some("A0:B1:C2:d4:e5:f6")), MAC).is_ok());
    assert!(check_console_serial(&e(Some("a0-b1-c2-d4-e5-f6")), MAC).is_ok());
    assert!(check_console_serial(&e(Some("a0b1c2d4e5f6")), "A0:B1:C2:d4:e5:f6").is_ok());
    assert!(
        check_console_serial(&e(None), MAC).is_ok(),
        "no serial: skipped"
    );
    assert!(
        check_console_serial(&e(Some("USB-JTAG")), MAC).is_ok(),
        "not a MAC: skipped"
    );
    assert!(
        check_console_serial(&e(Some("A0:B1:C2:D3:07")), MAC).is_ok(),
        "11 digits: not a MAC"
    );
    let r = check_console_serial(&e(Some("0A:1B:2C:3D:4E:5F")), MAC).unwrap_err();
    assert_eq!(r.kind, "console_other");
}

#[test]
fn recheck_rules() {
    let c = fake::console_entry(PATH, Some(SERIAL));
    assert!(recheck(std::slice::from_ref(&c), &c, true).is_ok());
    assert!(matches!(recheck(&[], &c, false), Err(FlashError::Lost(_))));
    assert!(matches!(
        recheck(&[fake::link_entry(PATH)], &c, false),
        Err(FlashError::Lost(_))
    ));
    let mut other_serial = c.clone();
    other_serial.serial = Some("FF:FF:FF:FF:FF:FF".into());
    assert!(recheck(&[other_serial], &c, false).is_err());
    let second = fake::console_entry("/dev/cu.usbmodem1101", None);
    let both = [c.clone(), second, fake::controller_entry()];
    assert_eq!(
        recheck(&both, &c, true).unwrap_err().reason_kind(false),
        "two_consoles"
    );
    assert!(recheck(&both, &c, false).is_ok());
}

/// serialport lists every macOS USB serial device twice (`/dev/cu.*` and `/dev/tty.*`): the guard keeps the call-out
/// device only, else every console would read as two (and the catch would refuse every time).
#[test]
fn the_macos_dial_in_twin_is_not_a_second_console() {
    let cu = fake::console_entry("/dev/cu.usbmodem21401", Some(SERIAL));
    let tty = fake::console_entry("/dev/tty.usbmodem21401", Some(SERIAL));
    let other = PortEntry {
        path: "/dev/cu.Bluetooth-Incoming-Port".into(),
        vid: None,
        pid: None,
        serial: None,
        product: None,
    };
    let mac = serial_listing(vec![tty.clone(), cu.clone(), other.clone()], true);
    assert_eq!(mac, [cu.clone(), other.clone()]);
    assert_eq!(m80_flash::ports::consoles(&mac).len(), 1);
    // Linux and Windows names are kept as they are
    let linux = vec![fake::console_entry("/dev/ttyACM0", Some(SERIAL))];
    assert_eq!(serial_listing(linux.clone(), false), linux);
}
