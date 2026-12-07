//! Every fault the guard crate's fake can inject (`m80_flash::fake::Fault`), through the job: the outcome and reason
//! the contract gives it (`docs/contracts/fw-update/README.md` "The keyboard" K5–K13, "Outcomes"; `fixtures/
//! device_cases.json` for the device checks), and what the job did to the chip (a refusal after the sync ends with a
//! hard reset and writes nothing; a write that does not verify leaves the chip in the downloader). Route `command`
//! from a linked m80fw 0.2.0 to the bundled 0.3.0 unless a test says otherwise; paused clock.

mod common;
mod fw_world;

use std::sync::atomic::Ordering;
use std::time::Duration;

use fw_world::*;
use m80_flash::fake::{FakeChip, Fault};
use m80_flash::partition::Partition;
use m80_ipc::api::fw::{FwStatus, Outcome, Stage};
use serde_json::{json, Value};

/// Runs the bundled update against `chip`; the keyboard links with 0.3.0 when the job gets to `restarting`.
async fn run(w: &World, chip: FakeChip) -> FwStatus {
    w.chips.put(chip);
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.flash_mode(Duration::from_secs(1)).await;
    let s = w
        .until("restarting or a result", |s| {
            s.job
                .as_ref()
                .is_some_and(|j| j.stage == Stage::Restarting || j.result.is_some())
        })
        .await;
    if s.job.as_ref().is_some_and(|j| j.result.is_some()) {
        return s;
    }
    w.boots("0.3.0", B030);
    w.finished().await
}

fn result(s: &FwStatus) -> (Outcome, String, Vec<String>) {
    let r = s.job.as_ref().unwrap().result.as_ref().unwrap();
    (
        r.outcome,
        r.reason.kind.clone(),
        r.refusals.iter().map(|x| x.kind.clone()).collect(),
    )
}

fn unit() -> FakeChip {
    FakeChip::unit(KB, &img020().0)
}

fn device_case(name: &str) -> Value {
    fixture("device_cases.json")["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no device case {name}"))
        .clone()
}

/// A refusal found after the sync: the device case's refusals, a hard reset last, nothing written.
async fn refused_after_sync(chip: FakeChip, case: &str) -> (World, FwStatus) {
    let w = World::new(Setup::default()).await;
    let s = run(&w, chip).await;
    let want: Vec<String> =
        serde_json::from_value(device_case(case)["expected"]["refusals"].clone()).unwrap();
    let (o, kind, refusals) = result(&s);
    assert_eq!(o, Outcome::Refused, "{case}");
    assert_eq!(refusals, want, "{case}");
    assert_eq!(kind, want[0], "{case}");
    let calls = w.chips.chip().calls();
    assert!(
        !calls.iter().any(|c| c.starts_with("write_region")),
        "{case}: {calls:?}"
    );
    assert_eq!(
        calls.last().map(String::as_str),
        Some("hard_reset"),
        "{case}: {calls:?}"
    );
    assert_eq!(device_case(case)["expected"]["after"], "hard reset");
    assert!(w.problems().is_empty());
    (w, s)
}

#[tokio::test(start_paused = true)]
async fn fault_no_sync() {
    let w = World::new(Setup::default()).await;
    let s = run(&w, unit().with(Fault::NoSync)).await;
    assert_eq!(result(&s).0, Outcome::NotFlashed);
    assert_eq!(result(&s).1, "sync_failed");
    assert!(!w
        .chips
        .chip()
        .calls()
        .iter()
        .any(|c| c.starts_with("write_region")));
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_lost_race() {
    // route command: the reset never reached the chip (the console went): lost, nothing written
    let w = World::new(Setup::default()).await;
    let s = run(&w, unit().with(Fault::LostRace)).await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::NotFlashed, "lost")
    );
    w.shutdown().await;
    // the catch: a lost race waits for "Try again"
    let w = World::new(Setup::linked("0.1.0", B010)).await;
    w.chips
        .put(FakeChip::unit(KB, &img010().0).with(Fault::LostRace));
    w.start(json!({"kind": "bundled"}), Value::Null).await;
    w.stage(Stage::Catch).await;
    w.kb.set(None);
    w.bus.unplug();
    w.until("plug in", |s| {
        s.job
            .as_ref()
            .is_some_and(|j| j.waiting_for == Some(m80_ipc::api::fw::WaitingFor::PlugIn))
    })
    .await;
    w.bus.console();
    let s = w
        .until("lost race", |s| {
            s.job.as_ref().is_some_and(|j| {
                j.retry_reason
                    .as_ref()
                    .is_some_and(|r| r.kind == "catch_lost_race")
            })
        })
        .await;
    assert_eq!(s.job.unwrap().attempt, 1);
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_disconnect_at_connecting() {
    let w = World::new(Setup::default()).await;
    let s = run(
        &w,
        unit().with(Fault::DisconnectAt {
            stage: "connecting",
            byte: 0,
        }),
    )
    .await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::NotFlashed, "lost")
    );
    assert!(w.problems().is_empty());
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_disconnect_at_checking() {
    let w = World::new(Setup::default()).await;
    let s = run(
        &w,
        unit().with(Fault::DisconnectAt {
            stage: "checking",
            byte: 0x8000,
        }),
    )
    .await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::NotFlashed, "lost")
    );
    assert!(w.problems().is_empty(), "nothing was written: no recovery");
    assert!(w.status().await.recovery.is_none());
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_disconnect_at_writing() {
    let w = World::new(Setup::default()).await;
    let half = (img030().0.len() / 2) as u64;
    let s = run(
        &w,
        unit().with(Fault::DisconnectAt {
            stage: "writing",
            byte: half,
        }),
    )
    .await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::WriteInterrupted, "write_lost")
    );
    assert_eq!(s.recovery.as_ref().unwrap().stage, Stage::Writing);
    assert_eq!(w.problems(), ["fw.recovery"]);
    assert_eq!(
        w.problem("fw.recovery").unwrap().detail,
        fixture("problem_cases.json")["examples"]["fw.recovery"]["detail"]
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_disconnect_at_verifying() {
    let w = World::new(Setup::default()).await;
    let s = run(
        &w,
        unit().with(Fault::DisconnectAt {
            stage: "verifying",
            byte: 0,
        }),
    )
    .await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::WriteInterrupted, "write_lost")
    );
    assert_eq!(s.recovery.as_ref().unwrap().stage, Stage::Verifying);
    assert_eq!(w.problems(), ["fw.recovery"]);
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_mac() {
    let (w, s) = refused_after_sync(
        unit().with(Fault::Mac("0a:1b:2c:3d:4e:5f".into())),
        "mac_differs",
    )
    .await;
    // the old firmware starts again and links: the fixture's state
    w.boots("0.2.0", B020);
    let s2 = w
        .until("linked again", |s| {
            s.keyboard.as_ref().is_some_and(|k| k.linked)
        })
        .await;
    assert_like(
        &serde_json::to_value(&s2).unwrap(),
        &fixture("ipc_fw_status_refused_device_mac.json")["result"],
        "device_mac",
    );
    assert_eq!(
        s.job.unwrap().result.unwrap().reason.text,
        "This is not the keyboard you confirmed."
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_revision_unreadable() {
    let (w, s) = refused_after_sync(unit().with(Fault::Revision(None)), "revision_unknown").await;
    assert_eq!(
        s.job.unwrap().result.unwrap().reason.text,
        "The keyboard\u{2019}s chip revision cannot be used (unknown)."
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_revision_differs_from_the_record() {
    let w = World::new(Setup {
        records: vec![(
            KB.into(),
            Some("0.2.0".into()),
            Some(format!("{B020}-hw")),
            Some(103),
        )],
        ..Setup::default()
    })
    .await;
    let s = run(&w, unit().with(Fault::Revision(Some(100)))).await;
    let want: Vec<String> =
        serde_json::from_value(device_case("revision_differs")["expected"]["refusals"].clone())
            .unwrap();
    assert_eq!(result(&s).2, want);
    assert_eq!(
        s.job.unwrap().result.unwrap().reason.text,
        "The keyboard\u{2019}s chip revision cannot be used (v1.0)."
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_revision_outside_the_images_range() {
    // the chip's revision v2.50 (no record yet): K8 passes, I9 refuses
    let (w, s) =
        refused_after_sync(unit().with(Fault::Revision(Some(250))), "image_revision").await;
    assert_eq!(
        s.job.unwrap().result.unwrap().reason.text,
        "This firmware does not support the keyboard\u{2019}s chip (revision v2.50)."
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_security() {
    let (w, _) = refused_after_sync(unit().with(Fault::Security(1)), "secure_boot").await;
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_flash_crypt_cnt() {
    let (w, _) = refused_after_sync(unit().with(Fault::FlashCryptCnt(1)), "flash_encryption").await;
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_chip_name() {
    let (w, _) = refused_after_sync(
        unit().with(Fault::ChipName("esp32s3".into(), Some(9))),
        "other_chip",
    )
    .await;
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_flash_size() {
    let (w, _) = refused_after_sync(unit().with(Fault::FlashSize(16 << 20)), "flash_16mb").await;
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_several_chip_facts() {
    let chip = unit()
        .with(Fault::Mac("0a:1b:2c:3d:4e:5f".into()))
        .with(Fault::FlashSize(16 << 20));
    let (w, s) = refused_after_sync(chip, "several_chip_facts").await;
    assert_eq!(s.job.unwrap().result.unwrap().refusals.len(), 2);
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_boot_region() {
    let (w, _) = refused_after_sync(unit().with(Fault::BootRegion), "boot_region").await;
    w.boots("0.2.0", B020);
    let s = w
        .until("linked again", |s| {
            s.keyboard.as_ref().is_some_and(|k| k.linked)
        })
        .await;
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_refused_boot_region.json")["result"],
        "boot_region",
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_partition_table() {
    let ota = vec![Partition {
        label: "ota_0".into(),
        ptype: 0,
        subtype: 0x10,
        offset: 0x10000,
        size: 0x300000,
    }];
    // another table also changes the boot region's hash: both refused (device case "boot_and_table")
    let (w, _) =
        refused_after_sync(unit().with(Fault::PartitionTable(ota)), "boot_and_table").await;
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_installed_app() {
    // the stock app in the slot: refused
    let stock = m80_flash::fake::app_image("smartKeyboard", "0.13.4", [0x77; 32]);
    let (w, _) =
        refused_after_sync(unit().with(Fault::InstalledApp(stock)), "installed_stock").await;
    w.shutdown().await;
    // a slot that does not parse: refused for a normal update ...
    let (w, _) = refused_after_sync(
        unit().with(Fault::InstalledApp(vec![0x00; 4096])),
        "installed_garbage_bundled",
    )
    .await;
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_installed_app_garbage_is_accepted_for_a_recovery() {
    // ... and accepted for a recovery (device case "installed_garbage_recovery"): the state it repairs
    let mut j = fixture("journal_write_interrupted.json");
    j["target"]["sha256"] = json!(sha_hex(&img030().0));
    let w = World::new(Setup {
        journal: Some(j),
        stored: vec![img030()],
        ..Setup::console("0.2.0", B020)
    })
    .await;
    w.chips
        .put(unit().with(Fault::InstalledApp(vec![0x00; 4096])));
    w.start(json!({"kind": "recovery"}), Value::Null).await;
    w.stage(Stage::Restarting).await;
    w.boots("0.3.0", B030);
    let s = w.finished().await;
    assert_eq!(result(&s).1, "updated");
    assert_eq!(
        device_case("installed_garbage_recovery")["expected"]["after"],
        "write"
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_readback_flip() {
    // a byte that reads back wrong whatever is written: one rewrite (A6), then verify_failed; the chip is left in
    // the downloader for the recovery (no hard reset)
    let w = World::new(Setup::default()).await;
    // past the installed app's end (so its read-back as the previous image is clean), inside the new image
    let at = 0x10000 + img020().0.len() as u32 + 100;
    assert!((at - 0x10000) < img030().0.len() as u32);
    let s = run(&w, unit().with(Fault::ReadbackFlip { at })).await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::WriteInterrupted, "verify_failed")
    );
    let calls = w.chips.chip().calls();
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.starts_with("write_region"))
            .count(),
        2,
        "{calls:?}"
    );
    assert!(!calls.iter().any(|c| c == "hard_reset"), "{calls:?}");
    assert!(w.chips.chip().in_downloader());
    assert_like(
        &serde_json::to_value(&s).unwrap(),
        &fixture("ipc_fw_status_write_interrupted_verify_failed.json")["result"],
        "verify_failed",
    );
    assert_eq!(w.problems(), ["fw.recovery"]);
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_md5_wrong() {
    let w = World::new(Setup::default()).await;
    let s = run(&w, unit().with(Fault::Md5Wrong)).await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::WriteInterrupted, "verify_failed")
    );
    assert_eq!(s.recovery.as_ref().unwrap().stage, Stage::Verifying);
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_bad_write() {
    // the first write puts one byte wrong; the one rewrite of A6 fixes it: updated
    let w = World::new(Setup::default()).await;
    let s = run(
        &w,
        unit().with(Fault::BadWrite {
            at: 0x10000 + 0x300,
        }),
    )
    .await;
    assert_eq!(result(&s).1, "updated");
    let calls = w.chips.chip().calls();
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.starts_with("write_region"))
            .count(),
        2,
        "{calls:?}"
    );
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_watchdog_fires_after() {
    // the watchdogs go off first (A5): a watchdog that would fire 9 s after the connect is never reached
    let w = World::new(Setup::default()).await;
    let s = run(
        &w,
        unit().with(Fault::WatchdogFiresAfter(Duration::from_secs(9))),
    )
    .await;
    assert_eq!(result(&s).1, "updated");
    let calls = w.chips.chip().calls();
    assert_eq!(
        calls[..2],
        ["connect".to_string(), "watchdogs_off".to_string()],
        "{calls:?}"
    );
    assert!(!w.chips.chip().watchdogs_on() || !w.chips.chip().in_downloader());
    w.shutdown().await;
    // a connection that took 6 s (on the guard's clock) to get there is ended: watchdog, nothing written
    let w = World::new(Setup::default()).await;
    w.chips.script.slow_connect_ms.store(6000, Ordering::SeqCst);
    let s = run(&w, unit()).await;
    assert_eq!(
        (result(&s).0, result(&s).1.as_str()),
        (Outcome::NotFlashed, "watchdog")
    );
    assert!(!w
        .chips
        .chip()
        .calls()
        .iter()
        .any(|c| c.starts_with("write_region")));
    w.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_console_serial() {
    // another MAC as the console's serial: K5 refuses before the port is opened (device case "console_other")
    let w = World::new(Setup::default()).await;
    let s = run(
        &w,
        unit().with(Fault::ConsoleSerial(Some("0A:1B:2C:3D:4E:5F".into()))),
    )
    .await;
    let (o, kind, refusals) = result(&s);
    assert_eq!((o, kind.as_str()), (Outcome::Refused, "console_other"));
    assert_eq!(refusals, ["console_other"]);
    assert_eq!(
        device_case("console_other")["expected"]["after"],
        "not opened"
    );
    assert!(w.bus.opened().is_empty(), "nothing opened");
    assert_eq!(w.chips.connects.load(Ordering::SeqCst), 0);
    w.shutdown().await;
    // a serial that is not a MAC, or none: K5 is skipped (device cases "serial_absent", "serial_not_mac")
    for serial in [None, Some("USB-JTAG".to_string())] {
        let w = World::new(Setup::default()).await;
        let s = run(&w, unit().with(Fault::ConsoleSerial(serial.clone()))).await;
        assert_eq!(result(&s).1, "updated", "{serial:?}");
        w.shutdown().await;
    }
}
