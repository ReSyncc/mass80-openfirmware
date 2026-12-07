//! The crate's constants and words against the contract's fixtures and the sources they come from: every reason
//! kind this crate produces is one of `fixtures/reason_kinds.json`; the offsets, ids and timeouts are
//! `fixtures/constants.json`'s; the LP_WDT registers are espflash 4.7.0's own; the vendor partition table is the
//! fixture's.
mod common;

use common::*;
use m80_flash::partition::{encode, factory_of, parse, vendor_table};
use m80_flash::{timeouts, KINDS, *};

#[test]
fn every_kind_the_crate_produces_is_a_contract_reason_kind() {
    let doc = fixture("reason_kinds.json");
    let known: Vec<&str> = doc["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["kind"].as_str().unwrap())
        .collect();
    for k in KINDS {
        assert!(known.contains(k), "{k} is not in reason_kinds.json");
    }
    // and each is a refusal or result the contract places where this crate reports it
    for k in [
        "console_other",
        "device_chip",
        "device_mac",
        "device_revision",
        "device_flash_size",
        "device_security",
        "boot_region",
        "partition_table",
        "installed_stock",
        "installed_unknown",
        "image_revision",
        "image_too_large",
        "two_consoles",
    ] {
        let row = doc["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["kind"] == k)
            .unwrap();
        assert_eq!(row["outcome"], "refused", "{k}");
    }
    for k in ["sync_failed", "watchdog", "lost", "port_busy", "cancelled"] {
        let row = doc["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["kind"] == k)
            .unwrap();
        assert_eq!(row["outcome"], "not_flashed", "{k}");
    }
    for k in ["write_lost", "verify_failed"] {
        let row = doc["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["kind"] == k)
            .unwrap();
        assert_eq!(row["outcome"], "write_interrupted", "{k}");
    }
    for k in [
        "catch_lost_race",
        "catch_never_appeared",
        "catch_sync_failed",
        "catch_still_plugged",
    ] {
        let row = doc["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["kind"] == k)
            .unwrap();
        assert_eq!(row["where"], serde_json::json!(["retry"]), "{k}");
    }
}

#[test]
fn the_constants_are_the_contracts() {
    let c = fixture("constants.json");
    assert_eq!(c["app_offset"], APP_OFFSET);
    assert_eq!(c["app_max"], APP_MAX);
    assert_eq!(
        c["boot_region"],
        serde_json::json!([BOOT_REGION.start, BOOT_REGION.end])
    );
    assert_eq!(c["flash_size"], FLASH_SIZE);
    assert_eq!(c["chip_id"], CHIP_ID_ESP32P4);
    assert_eq!(
        c["console_vid_pid"],
        serde_json::json!([CONSOLE_VID_PID.0, CONSOLE_VID_PID.1])
    );
    assert_eq!(
        c["link_vid_pid"],
        serde_json::json!([LINK_VID_PID.0, LINK_VID_PID.1])
    );
    assert_eq!(c["keyboard_vid"], KEYBOARD_VID);
    assert_eq!(
        c["test_hook_mark"].as_str().unwrap().as_bytes(),
        m80_flash::image::TEST_HOOK_MARK
    );
    let t = &c["timeouts_ms"];
    let ms = |d: std::time::Duration| d.as_millis() as u64;
    assert_eq!(t["unplug"].as_u64().unwrap(), ms(timeouts::UNPLUG));
    assert_eq!(
        t["unplug_poll"].as_u64().unwrap(),
        ms(timeouts::UNPLUG_POLL)
    );
    assert_eq!(t["plug_in"].as_u64().unwrap(), ms(timeouts::PLUG_IN));
    assert_eq!(
        t["catch_poll_max"].as_u64().unwrap(),
        ms(timeouts::CATCH_POLL_MAX)
    );
    assert_eq!(
        t["reset_to_watchdogs_off"].as_u64().unwrap(),
        ms(timeouts::RESET_TO_WATCHDOGS_OFF)
    );
    assert_eq!(t["connecting"].as_u64().unwrap(), ms(timeouts::CONNECTING));
    assert_eq!(t["checking"].as_u64().unwrap(), ms(timeouts::CHECKING));
    assert_eq!(t["writing"].as_u64().unwrap(), ms(timeouts::WRITING));
    assert_eq!(t["verifying"].as_u64().unwrap(), ms(timeouts::VERIFYING));
    assert_eq!(
        hex(&VENDOR_BOOT_REGION_SHA256),
        "cea3704df39ffa60fe9dff9b2466e77b8f25b2665b21cd59df186b5c1c6cf26b"
    );
    const {
        assert!(
            PARTITION_TABLE.start >= BOOT_REGION.start && PARTITION_TABLE.end <= BOOT_REGION.end
        )
    };
}

#[test]
fn the_watchdog_registers_are_espflashs_own() {
    // espflash 4.7.0 writes the same two registers in each write's begin() (target/flash_target/esp32.rs 86-106)
    let p4 = espflash::target::Chip::Esp32p4;
    assert_eq!(p4.wdt_wprotect(), Some(lp_wdt::WPROTECT));
    assert_eq!(p4.wdt_config0(), Some(lp_wdt::CONFIG0));
    assert_eq!(p4.wdt_config1(), Some(lp_wdt::CONFIG0 + 4));
    assert_eq!(
        (lp_wdt::SWD_CONFIG, lp_wdt::SWD_WPROTECT),
        (lp_wdt::CONFIG0 + 0x1C, lp_wdt::CONFIG0 + 0x20)
    );
    assert_eq!(lp_wdt::WKEY, 0x50D8_3AA1);
    assert_eq!(lp_wdt::SWD_AUTO_FEED_EN, 1 << 18);
    assert_eq!(p4.id(), CHIP_ID_ESP32P4);
}

#[test]
fn the_vendor_partition_table_is_the_fixtures() {
    let doc = fixture("device_cases.json");
    let want: Vec<(String, u64, u64, u64, u64)> = doc["vendor_partition_table"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["label"].as_str().unwrap().into(),
                p["type"].as_u64().unwrap(),
                p["subtype"].as_u64().unwrap(),
                p["offset"].as_u64().unwrap(),
                p["size"].as_u64().unwrap(),
            )
        })
        .collect();
    let got: Vec<(String, u64, u64, u64, u64)> = vendor_table()
        .into_iter()
        .map(|p| {
            (
                p.label,
                p.ptype.into(),
                p.subtype.into(),
                p.offset.into(),
                p.size.into(),
            )
        })
        .collect();
    assert_eq!(got, want);
    let bytes = encode(&vendor_table());
    assert_eq!(bytes.len(), 0xC00);
    assert_eq!(parse(&bytes).unwrap(), vendor_table());
    assert_eq!(factory_of(&bytes).unwrap(), (APP_OFFSET, APP_MAX));
    let mut bad = bytes.clone();
    bad[0] = 0x00;
    assert_eq!(factory_of(&bad).unwrap_err().kind, "partition_table");
    assert_eq!(
        factory_of(&[0xFF; 0xC00]).unwrap_err().kind,
        "partition_table"
    );
}

#[test]
fn macs_are_read_with_or_without_separators() {
    assert_eq!(
        normal_mac("A1:B2:C3:D4:E5:F6").as_deref(),
        Some("a1b2c3d4e5f6")
    );
    assert_eq!(
        normal_mac("a1-b2-c3-d4-e5-f6").as_deref(),
        Some("a1b2c3d4e5f6")
    );
    assert_eq!(normal_mac("a1b2c3d4e5f6").as_deref(), Some("a1b2c3d4e5f6"));
    for s in [
        "USB-JTAG",
        "",
        "a1b2c3d4e5f",
        "a1b2c3d4e5f6a",
        "g1b2c3d4e5f6",
        "a1 b2 c3 d4 e5 f6",
    ] {
        assert_eq!(normal_mac(s), None, "{s:?}");
    }
}

/// Every kind the source writes (`Refusal::new("…"`, `FlashError::tagged("…"`, the catch's `Some("…")`) is in
/// [`KINDS`], so a typo cannot reach the service as an unknown reason.
#[test]
fn every_kind_in_the_source_is_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = vec![];
    for f in std::fs::read_dir(&dir).unwrap() {
        let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
        let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for pat in [
            "Refusal::new( \"",
            "Refusal::new(\"",
            "tagged( \"",
            "tagged(\"",
            "=> Some(\"",
        ] {
            for (i, _) in flat.match_indices(pat) {
                let rest = &flat[i + pat.len()..];
                let kind = &rest[..rest.find('"').unwrap()];
                found.push(kind.to_string());
            }
        }
    }
    assert!(found.len() > 40, "{found:?}");
    for k in &found {
        assert!(
            KINDS.contains(&k.as_str()),
            "{k} is written in src/ but not listed in KINDS"
        );
    }
}
