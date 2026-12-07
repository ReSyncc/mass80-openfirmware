//! README "The keyboard: identity checks" K5–K13 with I9 and I10: every case of `fixtures/device_cases.json` against
//! the fake chip, through the guard as the job drives it (K5 on the console's entry before anything is opened, the
//! session's checks after the sync, the previous image, the write or the hard reset), comparing the refusals in
//! order and what was opened, read and written.
mod common;

use common::*;
use m80_flash::fake::{self, FakeChip, FakeClock, Fault};
use m80_flash::image::{check_image, read_back_manifest, CheckedImage};
use m80_flash::partition::Partition;
use m80_flash::ports::check_console_serial;
use m80_flash::{Expect, Stop, BOOT_REGION};
use sha2::{Digest, Sha256};

const KB: &str = "a1b2c3d4e5f6";

/// `bytes` with the header's revision range changed (and the appended SHA-256 made again).
fn with_revs(mut bytes: Vec<u8>, min: u16, max: u16) -> Vec<u8> {
    bytes[15..17].copy_from_slice(&min.to_le_bytes());
    bytes[17..19].copy_from_slice(&max.to_le_bytes());
    let n = bytes.len() - 32;
    let sha: [u8; 32] = Sha256::digest(&bytes[..n]).into();
    bytes[n..].copy_from_slice(&sha);
    bytes
}

fn target(c: &serde_json::Value) -> CheckedImage {
    let bytes = with_revs(
        fake::app_image("m80fw", "0.3.0", elf(0x30)),
        c["image"]["rev_min"].as_u64().unwrap() as u16,
        c["image"]["rev_max"].as_u64().unwrap() as u16,
    );
    let m = fake::manifest(&bytes);
    check_image(bytes, Some(&m), 1).unwrap()
}

fn installed(c: &serde_json::Value, target: &CheckedImage) -> Vec<u8> {
    if c["installed_is_target"].as_bool().unwrap() {
        return target.bytes().to_vec();
    }
    match c["installed"].as_str().unwrap() {
        "m80fw" => fake::app_image("m80fw", "0.2.0", elf(0x20)),
        "stock" => fake::app_image("smartKeyboard", "0.13.4", elf(0x50)),
        "other_project" => fake::app_image("blinky", "1.0.0", elf(0x60)),
        "garbage" => (0..4096u32).map(|i| (i * 31 + 7) as u8).collect(),
        other => panic!("installed {other}"),
    }
}

fn table(c: &serde_json::Value) -> Option<Vec<Partition>> {
    let t = c["partition_table"].as_array()?;
    Some(
        t.iter()
            .map(|p| Partition {
                label: p["label"].as_str().unwrap().into(),
                ptype: p["type"].as_u64().unwrap() as u8,
                subtype: p["subtype"].as_u64().unwrap() as u8,
                offset: p["offset"].as_u64().unwrap() as u32,
                size: p["size"].as_u64().unwrap() as u32,
            })
            .collect(),
    )
}

fn chip_for(c: &serde_json::Value, installed: &[u8], clock: &FakeClock) -> FakeChip {
    let ch = &c["chip"];
    let sec = &ch["security"];
    let mut chip = FakeChip::unit(KB, installed).on_clock(clock);
    if ch["chip"] != "ESP32-P4" || sec["chip_id"] != 18 {
        chip = chip.with(Fault::ChipName(
            ch["chip"].as_str().unwrap().into(),
            sec["chip_id"].as_u64().map(|v| v as u16),
        ));
    }
    if ch["mac"] != "a1:b2:c3:d4:e5:f6" {
        chip = chip.with(Fault::Mac(ch["mac"].as_str().unwrap().into()));
    }
    if ch["revision"] != 103 {
        chip = chip.with(Fault::Revision(ch["revision"].as_u64().map(|v| v as u16)));
    }
    if ch["flash_size"] != 8 << 20 {
        chip = chip.with(Fault::FlashSize(ch["flash_size"].as_u64().unwrap() as u32));
    }
    if sec["flags"] != 0 {
        chip = chip.with(Fault::Security(sec["flags"].as_u64().unwrap() as u32));
    }
    if sec["flash_crypt_cnt"] != 0 {
        chip = chip.with(Fault::FlashCryptCnt(
            sec["flash_crypt_cnt"].as_u64().unwrap() as u32,
        ));
    }
    if let Some(t) = table(c) {
        chip = chip.with(Fault::PartitionTable(t));
    }
    if !c["boot_region_vendor"].as_bool().unwrap() {
        chip = chip.with(Fault::BootRegion);
    }
    chip
}

/// What the "built-in" boot region hash is for this case: the chip's own region when the case says it is the
/// vendor's (so a different table alone is K12's), else the healthy unit's while the chip's differs (K11).
fn boot_hash(c: &serde_json::Value, chip: &FakeChip) -> [u8; 32] {
    if c["boot_region_vendor"].as_bool().unwrap() {
        let f = chip.flash();
        Sha256::digest(&f[BOOT_REGION.start as usize..BOOT_REGION.end as usize]).into()
    } else {
        chip.boot_region_sha256()
    }
}

#[test]
fn every_device_case_of_the_contract() {
    let doc = fixture("device_cases.json");
    let cases = doc["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 26);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let exp = &c["expected"];
        let want: Vec<&str> = exp["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap())
            .collect();
        let clock = FakeClock::new();
        let image = target(c);
        let inst = installed(c, &image);
        let chip = chip_for(c, &inst, &clock);
        let before = chip.flash();
        let source = c["source"].as_str().unwrap();
        let expect = Expect {
            mac: c["expect"]["mac"].as_str().unwrap().into(),
            revision: c["expect"]["record_revision"].as_u64().map(|r| r as u16),
            boot_region_sha256: boot_hash(c, &chip),
            allow_unknown_app: matches!(source, "recovery" | "previous"),
        };
        // K5, on the console's entry, before anything is opened
        let entry = fake::console_entry("/dev/cu.usbmodem21401", c["console_serial"].as_str());
        if let Err(r) = check_console_serial(&entry, &expect.mac) {
            assert_eq!(vec![r.kind], want, "{name}");
            assert_eq!(exp["opened"], false, "{name}");
            assert_eq!(exp["after"], "not opened", "{name}");
            assert!(
                chip.calls().is_empty(),
                "{name}: nothing was opened or sent"
            );
            continue;
        }
        assert_eq!(exp["opened"], true, "{name}");
        let mut s = session_on(&chip, &clock).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let checked = s.check(&expect, &image);
        let read_flash = chip.calls().iter().any(|c| c.starts_with("read "));
        assert_eq!(
            read_flash,
            exp["read_flash"].as_bool().unwrap(),
            "{name}: {:?}",
            chip.calls()
        );
        match checked {
            Err(Stop::Refused(r)) => {
                assert_eq!(kinds(&r), want, "{name}");
                assert_eq!(exp["after"], "hard reset", "{name}");
                assert_eq!(exp["may_write"], false, "{name}");
                assert!(
                    s.write(&image, &mut |_, _| {}).is_err(),
                    "{name}: no write after a refusal"
                );
                s.hard_reset().unwrap();
                assert_eq!(chip.calls().last().unwrap(), "hard_reset", "{name}");
                assert!(!chip.in_downloader());
                assert!(writes(&chip).is_empty(), "{name}: nothing written");
                assert_eq!(chip.flash(), before, "{name}: the flash is unchanged");
            }
            Err(Stop::Failed(e)) => panic!("{name}: {e}"),
            Ok(report) => {
                assert!(
                    want.is_empty(),
                    "{name}: passed, the contract refuses {want:?}"
                );
                assert_eq!(report.factory, (0x1_0000, 0x50_0000), "{name}");
                // A4: the previous image, when the slot holds m80fw whose build the keyboard reported, not the target
                let reported = c["installed_build_known"]
                    .as_bool()
                    .unwrap()
                    .then(|| format!("{}-hw", &hex(&elf(0x20))[..16]));
                let mut previous = None;
                if c["installed"] == "m80fw"
                    && reported.is_some()
                    && !c["installed_is_target"].as_bool().unwrap()
                {
                    let bytes = s
                        .read_installed(&mut |_, _| {})
                        .unwrap()
                        .expect("valid m80fw");
                    previous = read_back_manifest(&bytes, reported.as_deref().unwrap(), 1);
                }
                assert_eq!(
                    previous.is_some(),
                    exp["previous_read"].as_bool().unwrap(),
                    "{name}"
                );
                assert_eq!(
                    exp["may_write"].as_bool().unwrap(),
                    !c["dry_run"].as_bool().unwrap(),
                    "{name}"
                );
                if c["dry_run"].as_bool().unwrap() {
                    assert_eq!(exp["after"], "hard reset", "{name}");
                    s.hard_reset().unwrap();
                    assert!(
                        writes(&chip).is_empty(),
                        "{name}: a rehearsal writes nothing"
                    );
                    assert_eq!(chip.flash(), before, "{name}");
                } else {
                    assert_eq!(exp["after"], "write", "{name}");
                    s.write(&image, &mut |_, _| {}).unwrap();
                    s.verify(&image, &mut |_, _| {}).unwrap();
                    s.hard_reset().unwrap();
                    assert_eq!(
                        writes(&chip),
                        [format!("write_region 0x10000 0x{:x}", image.bytes().len())]
                    );
                    let after = chip.flash();
                    assert_eq!(
                        &after[0x1_0000..0x1_0000 + image.bytes().len()],
                        image.bytes(),
                        "{name}"
                    );
                    assert_eq!(
                        after[..0x1_0000],
                        before[..0x1_0000],
                        "{name}: nothing below the slot"
                    );
                    assert_eq!(
                        after[0x51_0000..],
                        before[0x51_0000..],
                        "{name}: nothing above the slot"
                    );
                }
            }
        }
    }
}

/// K8 with an unreadable revision, K6 for a foreign chip: refused before any flash is read, whatever the rest says.
#[test]
fn an_unreadable_revision_or_another_chip_reads_no_flash() {
    let image = checked("0.3.0", 0x30);
    for fault in [
        Fault::Revision(None),
        Fault::ChipName("ESP32-S3".into(), Some(9)),
        Fault::ChipName("ESP32-P4".into(), Some(13)),
        Fault::Security(1 << 6),
    ] {
        let chip = FakeChip::unit(MAC, &[]).with(fault.clone());
        let mut s = session(&chip);
        let r = match s.check(&expect(&chip), &image) {
            Err(Stop::Refused(r)) => r,
            other => panic!("{fault:?}: {other:?}"),
        };
        assert_eq!(r.len(), 1, "{fault:?}: {r:?}");
        assert!(
            !chip.calls().iter().any(|c| c.starts_with("read ")),
            "{fault:?}"
        );
        assert!(r[0].kind.starts_with("device_"), "{fault:?}: {r:?}");
        assert!(
            s.write(&image, &mut |_, _| {}).is_err(),
            "no write after a refusal"
        );
        assert!(
            s.read_installed(&mut |_, _| {}).is_err(),
            "nothing read after a refusal"
        );
    }
}

/// K13: a stock app is always refused (also for a recovery); another project or garbage only for a normal update.
#[test]
fn the_installed_app_rules() {
    let image = checked("0.3.0", 0x30);
    let stock = fake::app_image("smartKeyboard", "0.13.4", elf(9));
    let other = fake::app_image("blinky", "1.0.0", elf(9));
    for (slot, allow, want) in [
        (stock.clone(), false, vec!["installed_stock"]),
        (stock, true, vec!["installed_stock"]),
        (other.clone(), false, vec!["installed_unknown"]),
        (other, true, vec![]),
        (vec![], false, vec!["installed_unknown"]),
        (vec![], true, vec![]),
    ] {
        let chip = FakeChip::unit(MAC, &slot);
        let mut e = expect(&chip);
        e.allow_unknown_app = allow;
        let got = session(&chip).check(&e, &image);
        match got {
            Ok(_) => assert!(want.is_empty()),
            Err(Stop::Refused(r)) => assert_eq!(kinds(&r), want),
            Err(e) => panic!("{e:?}"),
        }
    }
}
