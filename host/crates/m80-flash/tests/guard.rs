//! The guard's sequence against the fake chip (README "Acceptance tests", fw-flash): only the app slot is ever
//! written, whatever the image or the table says; watchdogs off is the first call and a firing watchdog is never
//! reached; the verify's one rewrite and its refusal; a dropped connection in each stage; what the chip is left in.
mod common;

use common::*;
use m80_flash::fake::{FakeChip, FakeClock, FakeConnector, Fault};
use m80_flash::image::check_image;
use m80_flash::partition::{vendor_table, Partition};
use m80_flash::{
    fake, ChipInfo, Clock, Connector, FlashError, Flasher, Progress, SecurityInfo, Session, Stop,
    APP_MAX, APP_OFFSET, BOOT_REGION,
};
use std::time::Duration;

fn stop<T: std::fmt::Debug>(r: Result<T, Stop>) -> Stop {
    r.expect_err("a stop")
}

#[test]
fn watchdogs_off_is_the_first_call_after_the_sync_and_a_firing_watchdog_is_never_reached() {
    for fires in [Duration::from_secs(9), Duration::from_secs(20)] {
        let clock = FakeClock::new();
        let (old, _) = image("0.2.0", 1);
        let chip = FakeChip::unit(MAC, &old)
            .on_clock(&clock)
            .with(Fault::WatchdogFiresAfter(fires));
        let image = checked("0.3.0", 2);
        let mut s = session_on(&chip, &clock).unwrap();
        assert_eq!(chip.calls()[..2], ["connect", "watchdogs_off"]);
        assert!(!chip.watchdogs_on());
        // a slow session (the person reads the review, a long read) is never reset by the watchdog
        clock.advance(fires * 3);
        s.check(&expect(&chip), &image).unwrap();
        clock.advance(fires * 3);
        assert!(s.read_installed(&mut |_, _| {}).unwrap().is_some());
        s.write(&image, &mut |_, _| {}).unwrap();
        clock.advance(fires * 3);
        s.verify(&image, &mut |_, _| {}).unwrap();
        s.hard_reset().unwrap();
        assert!(
            chip.watchdogs_on(),
            "the hard reset starts the firmware, which arms it again"
        );
    }
}

#[test]
fn watchdogs_off_later_than_5_s_after_the_reset_ends_the_attempt() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let (flasher, at) = FakeConnector::new(&chip)
        .connect_at(Box::new(Opened))
        .unwrap();
    clock.advance(Duration::from_millis(5_001));
    let e = stop(Session::start(flasher, &clock, at.unwrap()));
    assert_eq!(e.kinds(false), ["watchdog"]);
    assert_eq!(chip.calls(), ["connect", "watchdogs_off", "hard_reset"]);
    // exactly 5 s is in time
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]).on_clock(&clock);
    let (flasher, at) = FakeConnector::new(&chip)
        .connect_at(Box::new(Opened))
        .unwrap();
    clock.advance(Duration::from_secs(5));
    assert!(Session::start(flasher, &clock, at.unwrap()).is_ok());
}

#[test]
fn a_watchdog_that_fired_before_the_watchdogs_went_off_is_a_lost_connection() {
    // after a catch the bootloader's 9 s watchdog may be the armed one
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[])
        .on_clock(&clock)
        .with(Fault::WatchdogFiresAfter(Duration::from_secs(9)));
    let (flasher, _) = FakeConnector::new(&chip)
        .connect_at(Box::new(Opened))
        .unwrap();
    clock.advance(Duration::from_secs(10));
    let e = stop(Session::start(flasher, &clock, clock.now()));
    assert_eq!(e.kinds(false), ["lost"]);
    assert!(!chip.in_downloader(), "the chip restarted by itself");
    assert!(writes(&chip).is_empty());
}

/// The write window: whatever the image and the table say, `write_region` is called for `[0x10000, 0x10000 + len)`
/// only, and only after a passed check of that image; the bootloader and the table are never written.
#[test]
fn only_the_app_slot_is_ever_written() {
    for extra in [0usize, 1, 3, 0x1000, 0x3FFF, 0x4000, 0x2_0000] {
        let image = checked_sized("0.3.0", 7, extra);
        let (old, _) = image_v("0.2.0");
        let chip = FakeChip::unit(MAC, &old);
        let before = chip.flash();
        let mut s = session(&chip);
        s.check(&expect(&chip), &image).unwrap();
        s.write(&image, &mut |_, _| {}).unwrap();
        s.verify(&image, &mut |_, _| {}).unwrap();
        assert_eq!(
            writes(&chip),
            [format!("write_region 0x10000 0x{:x}", image.bytes().len())]
        );
        let after = chip.flash();
        let end = APP_OFFSET as usize + image.bytes().len();
        assert_eq!(
            after[..APP_OFFSET as usize],
            before[..APP_OFFSET as usize],
            "below the slot"
        );
        assert_eq!(&after[APP_OFFSET as usize..end], image.bytes());
        let sector_end = end.div_ceil(0x1000) * 0x1000;
        assert!(
            after[end..sector_end].iter().all(|&b| b == 0xFF),
            "the rest of the last sector is erased"
        );
        assert_eq!(
            after[sector_end..],
            before[sector_end..],
            "above the image's last sector"
        );
    }
}

fn image_v(v: &str) -> (Vec<u8>, m80_flash::image::Manifest) {
    image(v, 3)
}

#[test]
fn a_crafted_table_or_a_too_large_image_is_refused_before_any_write() {
    let image = checked("0.3.0", 4);
    let factory_at = |offset: u32, size: u32| {
        let mut t = vendor_table();
        t[2].offset = offset;
        t[2].size = size;
        t
    };
    let tables: Vec<Vec<Partition>> = vec![
        factory_at(0x1_0000, 0x60_0000), // larger than the slot: would reach storage
        factory_at(0x1_0000, 0x30_0000), // smaller
        factory_at(0x0_8000, 0x50_0000), // over the table
        factory_at(0x2_0000, 0x50_0000), // elsewhere
        {
            let mut t = vendor_table();
            t[3].offset = 0x40_0000; // storage inside the slot
            t
        },
        {
            let mut t = vendor_table();
            t.push(Partition {
                label: "ota_0".into(),
                ptype: 0,
                subtype: 0x10,
                offset: 0x1_0000,
                size: 0x10_0000,
            });
            t
        },
    ];
    for t in tables {
        let chip = FakeChip::unit(MAC, &image_v("0.2.0").0).with(Fault::PartitionTable(t.clone()));
        let mut e = expect(&chip);
        let f = chip.flash();
        e.boot_region_sha256 = sha(&f[BOOT_REGION.start as usize..BOOT_REGION.end as usize]);
        let mut s = session(&chip);
        assert_eq!(
            stop_kinds(&stop(s.check(&e, &image))),
            ["partition_table"],
            "{t:?}"
        );
        assert!(s.write(&image, &mut |_, _| {}).is_err());
        assert!(writes(&chip).is_empty());
    }
    // an image larger than the slot cannot pass I1; one that fits the slot passes the window check
    assert_eq!(
        kinds(&check_image(vec![0; APP_MAX as usize + 1], None, 1).unwrap_err()),
        ["image_too_large"]
    );
}

fn sha(b: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(b).into()
}

#[test]
fn write_is_refused_without_a_check_of_the_same_image_on_the_same_connection() {
    let a = checked("0.3.0", 5);
    let b = checked("0.3.1", 6);
    let chip = FakeChip::unit(MAC, &image_v("0.2.0").0);
    let mut s = session(&chip);
    assert!(s.write(&a, &mut |_, _| {}).is_err(), "no check yet");
    assert!(s.verify(&a, &mut |_, _| {}).is_err(), "nothing written yet");
    s.check(&expect(&chip), &a).unwrap();
    assert!(
        s.write(&b, &mut |_, _| {}).is_err(),
        "checked for another image"
    );
    assert!(writes(&chip).is_empty());
    s.leave_in_downloader();
    // another connection starts unchecked
    let mut s = session(&chip);
    assert!(s.write(&a, &mut |_, _| {}).is_err());
    // a write happens once; a second write needs a new check
    s.check(&expect(&chip), &a).unwrap();
    s.write(&a, &mut |_, _| {}).unwrap();
    assert!(s.write(&a, &mut |_, _| {}).is_err());
    assert!(
        s.check(&expect(&chip), &a).is_err(),
        "no check after the write"
    );
    assert!(
        s.read_installed(&mut |_, _| {}).is_err(),
        "no previous image after the write"
    );
    assert_eq!(writes(&chip).len(), 1);
}

#[test]
fn a_verify_mismatch_gets_one_rewrite_then_refused_and_left_in_the_downloader() {
    let image = checked("0.3.0", 8);
    let at = APP_OFFSET + 0x80;
    for fault in [Fault::ReadbackFlip { at }, Fault::Md5Wrong] {
        let chip = FakeChip::unit(MAC, &image_v("0.2.0").0).with(fault.clone());
        let mut s = session(&chip);
        s.check(&expect(&chip), &image).unwrap();
        s.write(&image, &mut |_, _| {}).unwrap();
        let mut seen = vec![];
        let r = match s.verify(&image, &mut |d, t| seen.push((d, t))) {
            Err(Stop::Refused(r)) => r,
            other => panic!("{fault:?}: {other:?}"),
        };
        assert_eq!(kinds(&r), ["verify_failed"], "{fault:?}");
        assert_eq!(
            writes(&chip).len(),
            2,
            "{fault:?}: one rewrite on the same connection"
        );
        assert!(
            seen.windows(2).all(|w| w[0].0 <= w[1].0),
            "progress never goes back: {seen:?}"
        );
        assert!(!s.cancellable());
        assert!(s.write(&image, &mut |_, _| {}).is_err(), "no third write");
        s.leave_in_downloader();
        assert!(chip.in_downloader(), "{fault:?}: no hard reset (A6)");
        assert_ne!(chip.calls().last().unwrap(), "hard_reset");
    }
}

#[test]
fn a_bad_first_write_is_repaired_by_the_one_rewrite() {
    let image = checked("0.3.0", 9);
    let chip = FakeChip::unit(MAC, &image_v("0.2.0").0).with(Fault::BadWrite {
        at: APP_OFFSET + 0x40,
    });
    let mut s = session(&chip);
    s.check(&expect(&chip), &image).unwrap();
    s.write(&image, &mut |_, _| {}).unwrap();
    s.verify(&image, &mut |_, _| {}).unwrap();
    assert_eq!(writes(&chip).len(), 2);
    let f = chip.flash();
    assert_eq!(
        &f[APP_OFFSET as usize..APP_OFFSET as usize + image.bytes().len()],
        image.bytes()
    );
    s.hard_reset().unwrap();
}

/// A flasher whose write also changes the bootloader: the verify's boot-region compare refuses.
#[derive(Debug)]
struct Tampering(Box<dyn Flasher>, FakeChip);
impl Flasher for Tampering {
    fn watchdogs_off(&mut self) -> Result<(), FlashError> {
        self.0.watchdogs_off()
    }
    fn chip(&mut self) -> Result<ChipInfo, FlashError> {
        self.0.chip()
    }
    fn security(&mut self) -> Result<SecurityInfo, FlashError> {
        self.0.security()
    }
    fn read(&mut self, addr: u32, len: u32, p: Progress<'_>) -> Result<Vec<u8>, FlashError> {
        let mut b = self.0.read(addr, len, p)?;
        let tampered = self.1.calls().iter().any(|c| c.starts_with("write_region"));
        if tampered && addr == BOOT_REGION.start {
            b[0x10] ^= 1;
        }
        Ok(b)
    }
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
        self.0.md5(addr, len)
    }
    fn write_region(&mut self, addr: u32, data: &[u8], p: Progress<'_>) -> Result<(), FlashError> {
        self.0.write_region(addr, data, p)
    }
    fn hard_reset(&mut self) -> Result<(), FlashError> {
        self.0.hard_reset()
    }
}

#[test]
fn the_boot_region_is_compared_again_after_the_write() {
    let image = checked("0.3.0", 10);
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &image_v("0.2.0").0).on_clock(&clock);
    let inner = FakeConnector::new(&chip).connect(Box::new(Opened)).unwrap();
    let mut s = Session::start(
        Box::new(Tampering(inner, chip.clone())),
        &clock,
        clock.now(),
    )
    .unwrap();
    s.check(&expect(&chip), &image).unwrap();
    s.recheck_boot_region().unwrap();
    s.write(&image, &mut |_, _| {}).unwrap();
    assert_eq!(
        stop_kinds(&stop(s.verify(&image, &mut |_, _| {}))),
        ["boot_region"]
    );
    assert_eq!(
        writes(&chip).len(),
        1,
        "no rewrite for a changed boot region"
    );
}

#[test]
fn the_vendor_hash_refuses_any_other_boot_region() {
    let image = checked("0.3.0", 11);
    let chip = FakeChip::unit(MAC, &image_v("0.2.0").0);
    let mut e = expect(&chip);
    e.boot_region_sha256 = m80_flash::VENDOR_BOOT_REGION_SHA256;
    assert_eq!(
        stop_kinds(&stop(session(&chip).check(&e, &image))),
        ["boot_region"]
    );
}

#[test]
fn a_dropped_connection_in_each_stage() {
    let image = checked_sized("0.3.0", 12, 0x6000);
    let (old, _) = image_v("0.2.0");
    // connecting: the first call after the connect fails
    let chip = FakeChip::unit(MAC, &old).with(Fault::DisconnectAt {
        stage: "connecting",
        byte: 0,
    });
    let clock = FakeClock::new();
    let e = stop(session_on(&chip, &clock));
    assert_eq!(e.kinds(false), ["lost"]);
    // checking: in the boot region read
    let chip = FakeChip::unit(MAC, &old).with(Fault::DisconnectAt {
        stage: "checking",
        byte: 0x100,
    });
    let mut s = session(&chip);
    assert_eq!(stop_kinds(&stop(s.check(&expect(&chip), &image))), ["lost"]);
    assert!(writes(&chip).is_empty());
    assert!(s.hard_reset().is_err(), "the chip is gone");
    // checking, in the previous image's read
    let chip = FakeChip::unit(MAC, &old).with(Fault::DisconnectAt {
        stage: "checking",
        byte: 0x7000 + 0x120 + 0x40,
    });
    let mut s = session(&chip);
    s.check(&expect(&chip), &image).unwrap();
    assert_eq!(
        stop_kinds(&stop(s.read_installed(&mut |_, _| {}))),
        ["lost"]
    );
    // writing: part of the slot is written, the rest untouched; the kind is write_lost
    let at = 0x2345u64;
    let chip = FakeChip::unit(MAC, &old).with(Fault::DisconnectAt {
        stage: "writing",
        byte: at,
    });
    let before = chip.flash();
    let mut s = session(&chip);
    s.check(&expect(&chip), &image).unwrap();
    let e = s.write(&image, &mut |_, _| {}).unwrap_err();
    assert!(matches!(e, FlashError::Lost(_)));
    assert_eq!(e.reason_kind(true), "write_lost");
    let f = chip.flash();
    let slot = APP_OFFSET as usize;
    assert_eq!(
        &f[slot..slot + at as usize],
        &image.bytes()[..at as usize],
        "written up to the drop"
    );
    assert!(
        f[slot + at as usize..slot + 0x3000]
            .iter()
            .all(|&b| b == 0xFF),
        "the sector it was in: erased"
    );
    assert_eq!(
        f[slot + 0x3000..],
        before[slot + 0x3000..],
        "the sectors after it: untouched"
    );
    assert_eq!(f[..slot], before[..slot]);
    assert_eq!(
        stop_kinds(&stop(s.verify(&image, &mut |_, _| {}))),
        ["lost"]
    );
    assert!(!s.cancellable());
    // verifying: the MD5 never comes back
    let chip = FakeChip::unit(MAC, &old).with(Fault::DisconnectAt {
        stage: "verifying",
        byte: 0,
    });
    let mut s = session(&chip);
    s.check(&expect(&chip), &image).unwrap();
    s.write(&image, &mut |_, _| {}).unwrap();
    let e = stop(s.verify(&image, &mut |_, _| {}));
    assert_eq!(e.kinds(true), ["write_lost"]);
}

#[test]
fn read_installed_for_a_valid_a_stock_and_a_garbage_slot() {
    let (old, _) = image("0.2.0", 13);
    let chip = FakeChip::unit(MAC, &old);
    let mut seen = vec![];
    let got = session(&chip)
        .read_installed(&mut |d, t| seen.push((d, t)))
        .unwrap();
    assert_eq!(got.as_deref(), Some(&old[..]), "its own length");
    assert_eq!(seen.last(), Some(&(old.len() as u64, old.len() as u64)));
    let reads: Vec<String> = chip
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("read "))
        .collect();
    assert!(
        reads.iter().all(|r| {
            let mut it = r
                .split(' ')
                .skip(1)
                .map(|h| u32::from_str_radix(h.trim_start_matches("0x"), 16).unwrap());
            let (a, l) = (it.next().unwrap(), it.next().unwrap());
            a >= APP_OFFSET && a + l <= APP_OFFSET + APP_MAX
        }),
        "reads stay inside the slot: {reads:?}"
    );
    let stock = fake::app_image("smartKeyboard", "0.13.4", elf(14));
    let mut corrupt = old.clone();
    corrupt[200] ^= 0xFF; // an interrupted write: the header is fine, the body is not
    let huge_segment = {
        let mut b = old.clone();
        b[28..32].copy_from_slice(&0x60_0000u32.to_le_bytes());
        b
    };
    for slot in [
        stock,
        vec![],
        (0..4096u32).map(|i| i as u8).collect(),
        corrupt,
        huge_segment,
    ] {
        let chip = FakeChip::unit(MAC, &slot);
        assert_eq!(session(&chip).read_installed(&mut |_, _| {}).unwrap(), None);
    }
}

#[test]
fn failures_map_to_reason_kinds() {
    assert_eq!(FlashError::Lost("x".into()).reason_kind(false), "lost");
    assert_eq!(FlashError::Lost("x".into()).reason_kind(true), "write_lost");
    assert_eq!(
        FlashError::Other("sync_failed: no answer".into()).reason_kind(false),
        "sync_failed"
    );
    assert_eq!(
        FlashError::Other("watchdog: late".into()).reason_kind(false),
        "watchdog"
    );
    assert_eq!(
        FlashError::Other("port_busy: held".into()).reason_kind(false),
        "port_busy"
    );
    assert_eq!(
        FlashError::Other("two_consoles: 2".into()).reason_kind(false),
        "two_consoles"
    );
    assert_eq!(
        FlashError::Other("watchdogs: not a tag".into()).reason_kind(false),
        "lost"
    );
    assert_eq!(
        FlashError::Other("anything".into()).reason_kind(true),
        "write_lost"
    );
    // the fake's connect faults
    let chip = FakeChip::unit(MAC, &[]).with(Fault::NoSync);
    let e = FakeConnector::new(&chip)
        .connect(Box::new(Opened))
        .unwrap_err();
    assert_eq!(e.reason_kind(false), "sync_failed");
    let chip = FakeChip::unit(MAC, &[]).with(Fault::LostRace);
    let e = FakeConnector::new(&chip)
        .connect(Box::new(Opened))
        .unwrap_err();
    assert!(matches!(e, FlashError::Lost(_)));
}

#[test]
fn cancellable_until_the_write_begins() {
    let image = checked("0.3.0", 15);
    let chip = FakeChip::unit(MAC, &image_v("0.2.0").0);
    let mut s = session(&chip);
    assert!(s.cancellable());
    s.check(&expect(&chip), &image).unwrap();
    assert!(s.cancellable(), "checking: cancel = hard reset");
    s.write(&image, &mut |_, _| {}).unwrap();
    assert!(!s.cancellable(), "writing, verifying: not cancellable");
    s.verify(&image, &mut |_, _| {}).unwrap();
    assert!(!s.cancellable());
    // a cancel while checking is the hard reset: the installed firmware starts again
    let chip = FakeChip::unit(MAC, &image_v("0.2.0").0);
    let before = chip.flash();
    let mut s = session(&chip);
    s.check(&expect(&chip), &image).unwrap();
    s.hard_reset().unwrap();
    assert!(!chip.in_downloader());
    assert_eq!(chip.flash(), before);
}

/// README "Cancel" (`fixtures/cancel_cases.json`) for the stages the guard runs: `connecting` and `checking` end with
/// the hard reset (the installed firmware starts again, nothing written); from `writing` on nothing can cancel; at the
/// catch's waits the console is not open and nothing is sent.
#[test]
fn the_contracts_cancel_cases_for_the_guards_stages() {
    use m80_flash::catch::{catch_once, CatchEvent, CatchOutcome};
    use m80_flash::fake::FakePorts;
    use std::sync::atomic::{AtomicBool, Ordering};
    let doc = fixture("cancel_cases.json");
    let mut seen = 0;
    for c in doc["cases"].as_array().unwrap() {
        if c.get("job_id").is_some() {
            continue; // another job's id: the service's
        }
        let stage = c["stage"].as_str().unwrap();
        let exp = &c["expected"];
        let image = checked("0.3.0", 16);
        let (old, _) = image_v("0.2.0");
        match stage {
            "connecting" | "checking" => {
                seen += 1;
                assert_eq!(exp["hard_reset"], true);
                let chip = FakeChip::unit(MAC, &old);
                let before = chip.flash();
                let mut s = session(&chip);
                if stage == "checking" {
                    s.check(&expect(&chip), &image).unwrap();
                }
                assert!(s.cancellable(), "{stage}");
                s.hard_reset().unwrap();
                assert!(!chip.in_downloader(), "{stage}: {}", exp["keyboard_after"]);
                assert_eq!(chip.flash(), before);
                assert_eq!(exp["result"]["written"], "no");
            }
            "writing" | "verifying" => {
                seen += 1;
                assert_eq!(exp["error"]["data"]["kind"], "not_cancellable");
                let chip = FakeChip::unit(MAC, &old);
                let mut s = session(&chip);
                s.check(&expect(&chip), &image).unwrap();
                s.write(&image, &mut |_, _| {}).unwrap();
                assert!(!s.cancellable(), "{stage}");
                if stage == "verifying" {
                    s.verify(&image, &mut |_, _| {}).unwrap();
                    assert!(!s.cancellable());
                }
            }
            "catch" if c["waiting_for"] != "retry" => {
                seen += 1;
                assert_eq!(
                    (exp["hard_reset"].as_bool(), exp["result"]["kind"].as_str()),
                    (Some(false), Some("cancelled"))
                );
                let clock = FakeClock::new();
                let chip = FakeChip::unit(MAC, &old).on_clock(&clock);
                let ports = FakePorts::new(&clock);
                ports.keyboard("/dev/cu.usbmodem21401", Some(Duration::from_secs(1)));
                ports.chip_console(&chip, "/dev/cu.usbmodem21401", Duration::from_secs(3), None);
                let when = if c["waiting_for"] == "unplug" {
                    CatchEvent::WaitingUnplug
                } else {
                    CatchEvent::WaitingPlug
                };
                let cancel = AtomicBool::new(false);
                let out = catch_once(
                    &ports,
                    &FakeConnector::new(&chip),
                    &clock,
                    &cancel,
                    &mut |e| {
                        if e == when {
                            cancel.store(true, Ordering::SeqCst);
                        }
                    },
                );
                assert!(matches!(out, CatchOutcome::Cancelled));
                assert!(
                    ports.opened().is_empty() && chip.calls().is_empty(),
                    "nothing opened, nothing sent"
                );
            }
            _ => {}
        }
    }
    assert_eq!(
        seen, 6,
        "connecting, checking, writing, verifying, the catch's two waits"
    );
}
