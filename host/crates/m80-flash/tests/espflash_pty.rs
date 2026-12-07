//! The espflash wrapper ([`EspflashConnector`] and its flasher, `src/esp.rs`) against the fake ROM-downloader peer of
//! `tests/rom_peer` on a pseudo-terminal pair (README "Acceptance tests": "if espflash's `Connection` accepts such a
//! port" — it does: `Connection::new` takes a `serialport::TTYPort`, and `TTYPort::pair` makes one; no device is
//! involved). The real espflash 4.7.0 code runs unchanged; only the reset lines are simulated (a pseudo-terminal has
//! no DTR/RTS): the peer starts as a running app that answers nothing until the connector's reset.
#![cfg(unix)]

mod common;
mod rom_peer;

use common::*;
use m80_flash::fake::{self, FakeChip};
use m80_flash::{lp_wdt, Connector, EspflashConnector, Session, Stop, SystemClock, APP_OFFSET};
use rom_peer::{Config, Peer};
use sha2::{Digest, Sha256};
use std::time::Duration;

const SERIAL: &str = "A0:B1:C2:d4:e5:f6";
const MAC_BYTES: [u8; 6] = [0xa0, 0xb1, 0xc2, 0xd4, 0xe5, 0xf6];
/// esptool 5.6.0's `stub_flasher/2/esp32p4-rev1.json` (esp-flasher-stub v1.4.1), equal to espflash 4.7.0's
/// `resources/stubs/esp32p4rc1.toml`: its entry, text address and text SHA-256 (both checked by hand, 2026-11-15).
const RC1_ENTRY: u32 = 0x4FF1_1476;
const RC1_TEXT: u32 = 0x4FF1_0000;
const RC1_TEXT_SHA256: &str = "240bc4588401b3ccf2ff94cf05f2f9177fa25111cb7ef8ed449b2b71977e8ba4";

fn peer_with(
    cfg: impl FnOnce(&mut Config),
    installed: &[u8],
) -> (
    Box<dyn m80_flash::ports::ConsolePort>,
    Peer,
    FakeChip,
    fake::PtyLines,
) {
    let chip = FakeChip::unit(MAC, installed);
    let (console, master, lines) = fake::pty_console(Some(SERIAL)).expect("a pseudo-terminal pair");
    let mut c = Config::unit(chip.flash(), MAC_BYTES);
    cfg(&mut c);
    let peer = Peer::spawn(master, lines.clone(), c);
    (console, peer, chip, lines)
}

#[test]
fn the_whole_guard_runs_over_espflash_against_the_fake_rom() {
    let (old, _) = image("0.2.0", 1);
    let image = checked_sized("0.3.0", 2, 0x9000);
    let (console, peer, chip, lines) = peer_with(
        |c| c.wdt_fires_after = Some(Duration::from_millis(400)),
        &old,
    );
    let before = peer.state().flash.clone();
    let (flasher, at) = EspflashConnector
        .connect_at(console)
        .expect("connected over espflash");
    let mut s = Session::start(flasher, &SystemClock, at.expect("the reset instant")).unwrap();
    let report = s.check(&expect(&chip), &image).unwrap();
    assert_eq!(report.chip.chip, "ESP32-P4");
    assert_eq!(report.chip.revision, 103);
    assert_eq!(report.chip.mac, "a0:b1:c2:d4:e5:f6");
    assert_eq!(
        report.chip.flash_size,
        8 << 20,
        "the JEDEC answer 0x172085: 8 MB"
    );
    assert_eq!(report.security.chip_id, Some(18));
    assert_eq!(report.factory, (0x1_0000, 0x50_0000));
    assert_eq!(report.installed.as_ref().unwrap().version, "0.2.0");
    // the RTC watchdog would have reset the chip 400 ms after the reset: it was switched off
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        s.read_installed(&mut |_, _| {}).unwrap().as_deref(),
        Some(&old[..])
    );
    let mut seen = vec![];
    s.write(&image, &mut |d, t| seen.push((d, t))).unwrap();
    assert_eq!(
        seen.last(),
        Some(&(image.bytes().len() as u64, image.bytes().len() as u64))
    );
    s.verify(&image, &mut |_, _| {}).unwrap();
    s.hard_reset().unwrap();
    assert_eq!(lines.events(), ["reset_into_downloader", "hard_reset"]);
    // the peer takes the simulated lines on its next turn
    let t = std::time::Instant::now();
    while peer.state().hard_resets == 0 && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }

    let st = peer.state();
    assert!(
        !st.wdt_fired && !st.wdt_on && st.swd_auto_feed,
        "watchdog off, super-watchdog fed"
    );
    // wire order: the syncs, the chip detection, then the watchdogs, before any eFuse read, the stub or a flash command
    let log: Vec<String> = st.log.iter().map(|c| c.what.clone()).collect();
    let first = log.iter().position(|w| w != "SYNC").unwrap();
    assert!(first >= 1, "{log:?}");
    let wdt = [
        format!(
            "WRITE_REG 0x{:08x} 0x{:08x}",
            lp_wdt::WPROTECT,
            lp_wdt::WKEY
        ),
        format!("WRITE_REG 0x{:08x} 0x00000000", lp_wdt::CONFIG0),
        format!("WRITE_REG 0x{:08x} 0x00000000", lp_wdt::WPROTECT),
        format!(
            "WRITE_REG 0x{:08x} 0x{:08x}",
            lp_wdt::SWD_WPROTECT,
            lp_wdt::WKEY
        ),
        format!("READ_REG 0x{:08x}", lp_wdt::SWD_CONFIG),
        format!(
            "WRITE_REG 0x{:08x} 0x{:08x}",
            lp_wdt::SWD_CONFIG,
            lp_wdt::SWD_AUTO_FEED_EN
        ),
        format!("WRITE_REG 0x{:08x} 0x00000000", lp_wdt::SWD_WPROTECT),
    ];
    assert_eq!(log[first], "GET_SECURITY_INFO", "{log:?}");
    assert_eq!(log[first + 1..first + 1 + wdt.len()], wdt, "{log:?}");
    // the rc1 stub, the one esptool 5.6.0 ran on the unit
    assert_eq!(st.mem_entry, Some(RC1_ENTRY));
    let text = st
        .mem
        .iter()
        .find(|(a, _)| *a == RC1_TEXT)
        .expect("the stub's text");
    assert_eq!(hex(&Sha256::digest(&text.1)), RC1_TEXT_SHA256);
    // only the app slot was written: every flash begin at 0x10000 of the image's size, no erase command
    assert!(
        !st.log.iter().any(|c| c.op == 0xD0 || c.op == 0xD1),
        "no erase command"
    );
    assert!(!st.flash_begins.is_empty());
    assert!(
        st.flash_begins
            .iter()
            .all(|&(o, n)| o == APP_OFFSET && n as usize == image.bytes().len()),
        "{:?}",
        st.flash_begins
    );
    assert!(st
        .erases
        .iter()
        .all(|&(o, n)| o == APP_OFFSET
            && n as usize <= image.bytes().len().div_ceil(0x1000) * 0x1000));
    let end = APP_OFFSET as usize + image.bytes().len();
    assert_eq!(&st.flash[APP_OFFSET as usize..end], image.bytes());
    assert_eq!(
        st.flash[..APP_OFFSET as usize],
        before[..APP_OFFSET as usize],
        "bootloader and table untouched"
    );
    let sector_end = end.div_ceil(0x1000) * 0x1000;
    assert_eq!(st.flash[sector_end..], before[sector_end..]);
    assert_eq!(st.hard_resets, 1);
}

#[test]
fn a_bad_write_is_caught_by_the_md5_and_written_once_more() {
    let (old, _) = image("0.2.0", 3);
    let image = checked("0.3.0", 4);
    let (console, peer, chip, lines) =
        peer_with(|c| c.bad_write_at = Some(APP_OFFSET + 0x44), &old);
    let (flasher, at) = EspflashConnector.connect_at(console).unwrap();
    let mut s = Session::start(flasher, &SystemClock, at.unwrap()).unwrap();
    s.check(&expect(&chip), &image).unwrap();
    s.write(&image, &mut |_, _| {}).unwrap();
    s.verify(&image, &mut |_, _| {}).unwrap();
    let st = peer.state();
    assert_eq!(st.flash_begins.len(), 2, "the one rewrite");
    assert_eq!(
        &st.flash[APP_OFFSET as usize..APP_OFFSET as usize + image.bytes().len()],
        image.bytes()
    );
    drop(st);
    s.leave_in_downloader();
    assert_eq!(
        lines.events(),
        ["reset_into_downloader"],
        "no hard reset after leaving"
    );
}

#[test]
fn another_chip_gets_no_register_write_and_no_stub() {
    let (console, peer, chip, lines) = peer_with(|c| c.chip_id = 9, &[]);
    let (flasher, at) = EspflashConnector.connect_at(console).unwrap();
    let mut s = Session::start(flasher, &SystemClock, at.unwrap()).unwrap();
    let image = checked("0.3.0", 5);
    match s.check(&expect(&chip), &image) {
        Err(Stop::Refused(r)) => assert_eq!(kinds(&r)[0], "device_chip", "{r:?}"),
        other => panic!("{other:?}"),
    }
    s.hard_reset().unwrap();
    let st = peer.state();
    assert!(
        !st.log.iter().any(|c| c.op == 0x09),
        "no WRITE_REG: {:?}",
        st.log
    );
    assert!(!st.log.iter().any(|c| c.op == 0x05), "no stub");
    assert!(
        !st.log.iter().any(|c| c.op == 0xD2 || c.op == 0x13),
        "no flash read"
    );
    assert_eq!(lines.events(), ["reset_into_downloader", "hard_reset"]);
}

#[test]
fn an_unreadable_revision_loads_no_stub_and_is_refused() {
    let (console, peer, chip, _lines) = peer_with(|c| c.revision = None, &[]);
    let (flasher, at) = EspflashConnector.connect_at(console).unwrap();
    let mut s = Session::start(flasher, &SystemClock, at.unwrap()).unwrap();
    let r = match s.check(&expect(&chip), &checked("0.3.0", 6)) {
        Err(Stop::Refused(r)) => r,
        other => panic!("{other:?}"),
    };
    assert!(kinds(&r).contains(&"device_revision"), "{r:?}");
    let st = peer.state();
    assert!(!st.wdt_on, "the watchdogs went off all the same");
    assert!(
        !st.log.iter().any(|c| c.op == 0x05),
        "no stub: espflash would pick the rev-3 one"
    );
    assert!(!st
        .log
        .iter()
        .any(|c| c.op == 0xD2 || c.op == 0x13 || c.op == 0x10 || c.op == 0x02));
}

#[test]
fn a_chip_that_does_not_answer_the_sync() {
    let (console, peer, _chip, lines) = peer_with(|c| c.sync = false, &[]);
    let e = EspflashConnector.connect_at(console).unwrap_err();
    assert_eq!(e.reason_kind(false), "sync_failed", "{e}");
    assert_eq!(lines.events(), ["reset_into_downloader"]);
    assert!(
        peer.state().log.iter().all(|c| c.op == 0x08),
        "only SYNC was sent"
    );
}
