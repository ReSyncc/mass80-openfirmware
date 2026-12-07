//! What the stub (FU-P2) promises fw-host: the constants, the stub's image checks, the guard's sequence over the
//! healthy fakes, the catch over a scripted bus, and that nothing reaches a device. Every check here holds for the
//! finished crate too (fw-flash keeps them and adds the refusals and faults).
use m80_flash::catch::{catch_once, CatchEvent, CatchOutcome};
use m80_flash::fake::{self, FakeChip, FakeClock, FakeConnector, FakePorts};
use m80_flash::image::{build_id, check_image, parse_app_image, Manifest, MANIFEST_REQUIRED};
use m80_flash::ports::{ConsolePort, PortEntry, PortWorld, SystemPorts};
use m80_flash::*;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const MAC: &str = "a0b1c2d4e5f6";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn elf(n: u8) -> [u8; 32] {
    let mut e = [0u8; 32];
    for (i, b) in e.iter_mut().enumerate() {
        *b = n.wrapping_add(i as u8);
    }
    e
}

fn image(version: &str, n: u8) -> (Vec<u8>, Manifest) {
    let bytes = fake::app_image("m80fw", version, elf(n));
    let m = fake::manifest(&bytes);
    (bytes, m)
}

#[test]
fn the_vendor_boot_region_hash_is_the_units() {
    assert_eq!(
        hex(&VENDOR_BOOT_REGION_SHA256),
        "cea3704df39ffa60fe9dff9b2466e77b8f25b2665b21cd59df186b5c1c6cf26b"
    );
    assert_eq!(BOOT_REGION, 0x2000..0x9000);
    assert_eq!(
        (APP_OFFSET, APP_MAX, FLASH_SIZE),
        (0x1_0000, 0x50_0000, 8 << 20)
    );
}

#[test]
fn a_synthetic_image_parses_with_its_descriptor() {
    let (bytes, m) = image("0.3.0", 0x1a);
    let img = parse_app_image(&bytes).expect("parses");
    assert_eq!(img.chip_id, CHIP_ID_ESP32P4);
    assert_eq!((img.min_rev, img.max_rev), (0, 199));
    assert_eq!(
        (img.flash.size, img.flash.mode.as_str(), img.flash.freq_mhz),
        (8 << 20, "dio", 40)
    );
    let desc = img.desc.expect("descriptor");
    assert_eq!(
        (desc.project.as_str(), desc.version.as_str()),
        ("m80fw", "0.3.0")
    );
    assert_eq!(build_id(&desc).as_deref(), Some(&hex(&elf(0x1a))[..16]));
    assert_eq!(
        m.build(),
        Some(format!("{}-hw", &hex(&elf(0x1a))[..16]).as_str())
    );
    assert_eq!(
        (m.size(), m.sha256().map(str::len), m.proto()),
        (Some(bytes.len() as u64), Some(64), Some(1))
    );
    let zeros = fake::app_image("m80fw", "0.3.0", [0; 32]);
    assert_eq!(
        build_id(parse_app_image(&zeros).unwrap().desc.as_ref().unwrap()),
        None
    );
}

#[test]
fn broken_images_are_image_invalid() {
    let (bytes, _) = image("0.3.0", 1);
    let mut flipped = bytes.clone();
    flipped[100] ^= 1; // a segment byte: the checksum no longer matches
    let mut trailing = bytes.clone();
    trailing.push(0);
    let mut magic = bytes.clone();
    magic[0] = 0;
    for b in [flipped, trailing, magic, bytes[..20].to_vec()] {
        assert_eq!(parse_app_image(&b).unwrap_err().kind, "image_invalid");
    }
}

#[test]
fn the_stub_checks_i1_and_the_manifests_sha256_and_size() {
    let (bytes, m) = image("0.3.0", 2);
    let ok = check_image(bytes.clone(), Some(&m), 1).expect("accepted");
    assert_eq!(ok.bytes(), &bytes[..]);
    assert_eq!(Some(hex(&ok.sha256()).as_str()), m.sha256());
    assert_eq!(ok.manifest(), &m);
    assert_eq!(ok.image().desc.as_ref().unwrap().version, "0.3.0");

    let kinds = |r: Vec<Refusal>| {
        r.into_iter()
            .map(|r| (r.kind, r.detail))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        kinds(check_image(bytes.clone(), None, 1).unwrap_err()),
        [("manifest_missing", "no manifest".into())]
    );
    let mut wrong = m.clone();
    wrong.0["sha256"] = m.sha256().unwrap().to_uppercase().into(); // compared exactly
    wrong.0["size"] = (bytes.len() + 1).into();
    assert_eq!(
        kinds(check_image(bytes.clone(), Some(&wrong), 1).unwrap_err()),
        [("manifest_mismatch", "differs: sha256, size".into())]
    );
    wrong.0.as_object_mut().unwrap().remove("size");
    wrong.0["sha256"] = m.sha256().unwrap().into();
    assert_eq!(
        kinds(check_image(bytes.clone(), Some(&wrong), 1).unwrap_err()),
        [("manifest_mismatch", "differs: size".into())]
    );
    let big = vec![0u8; APP_MAX as usize + 1];
    let r = check_image(big, None, 1).unwrap_err();
    assert_eq!(
        r.iter().map(|r| r.kind).collect::<Vec<_>>(),
        ["image_too_large"],
        "I1 ends the check"
    );
}

#[test]
fn manifests_read_as_ipc_md_section_4_writes_them() {
    let text = r#"{"v": 1, "project": "m80fw", "version": "0.3.0", "build": "1a2b3c4d5e6f7a8b-hw",
        "sha256": "ab", "size": 1123456, "chip_id": 18, "rev_min": 0, "rev_max": 199,
        "flash": {"size_mb": 8, "mode": "dio", "freq_mhz": 40}, "proto": 1, "idf": "v5.5.1",
        "built": "Nov 14 2026 09:32:00", "made_by": "tools/hw/preflight.sh", "later": true}"#;
    let m = Manifest::from_text(text);
    assert_eq!(m, serde_json::from_str::<Manifest>(text).unwrap());
    assert_eq!(
        (m.version(), m.build(), m.size(), m.proto()),
        (
            Some("0.3.0"),
            Some("1a2b3c4d5e6f7a8b-hw"),
            Some(1123456),
            Some(1)
        )
    );
    assert_eq!(
        (m.idf(), m.built()),
        (Some("v5.5.1"), Some("Nov 14 2026 09:32:00"))
    );
    assert_eq!(
        Manifest::from_text("{\"v\": 1,").0,
        serde_json::Value::Null,
        "not JSON: not an object"
    );
    assert_eq!(MANIFEST_REQUIRED.len(), 11);
}

fn expect(chip: &FakeChip) -> Expect {
    Expect {
        mac: MAC.into(),
        revision: Some(103),
        boot_region_sha256: chip.boot_region_sha256(),
        allow_unknown_app: false,
    }
}

fn connected(chip: &FakeChip) -> Session {
    let clock = FakeClock::new();
    let flasher = FakeConnector::new(chip)
        .connect(Box::new(Opened))
        .expect("the fake connects");
    Session::start(flasher, &clock, clock.now())
        .map_err(|e| format!("{e:?}"))
        .expect("started")
}

#[derive(Debug)]
struct Opened;
impl ConsolePort for Opened {}

#[test]
fn the_guard_writes_the_app_slot_only_and_verifies_it() {
    let (old, _) = image("0.2.0", 3);
    let (new, m) = image("0.3.0", 4);
    let chip = FakeChip::unit(MAC, &old);
    let before = chip.flash();
    let checked = check_image(new.clone(), Some(&m), 1).unwrap();

    let mut s = connected(&chip);
    assert_eq!(
        chip.calls()[..2],
        ["connect", "watchdogs_off"],
        "watchdogs off first after the sync"
    );
    assert!(!chip.watchdogs_on());
    let report = s
        .check(&expect(&chip), &checked)
        .map_err(|e| format!("{e:?}"))
        .unwrap();
    assert_eq!(report.factory, (APP_OFFSET, APP_MAX));
    assert_eq!(report.chip.mac, MAC);
    assert_eq!(report.boot_region_sha256, chip.boot_region_sha256());
    assert_eq!(
        report.installed.as_ref().map(|d| d.version.as_str()),
        Some("0.2.0")
    );
    let mut seen = vec![];
    let previous = s
        .read_installed(&mut |d, t| seen.push((d, t)))
        .map_err(|e| format!("{e:?}"))
        .unwrap();
    assert_eq!(
        previous.as_deref(),
        Some(&old[..]),
        "the installed app, its own length"
    );
    assert_eq!(seen.last(), Some(&(old.len() as u64, old.len() as u64)));
    s.write(&checked, &mut |_, _| {}).unwrap();
    s.verify(&checked, &mut |_, _| {})
        .map_err(|e| format!("{e:?}"))
        .unwrap();
    s.hard_reset().unwrap();

    let after = chip.flash();
    let at = APP_OFFSET as usize;
    assert_eq!(&after[at..at + new.len()], &new[..]);
    assert_eq!(
        after[..at],
        before[..at],
        "nothing below the app slot changed"
    );
    assert_eq!(
        after[at + new.len()..],
        before[at + new.len()..],
        "nothing after the image changed"
    );
    let writes: Vec<_> = chip
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("write_region"))
        .collect();
    assert_eq!(writes, [format!("write_region 0x10000 0x{:x}", new.len())]);
    assert_eq!(chip.calls().last().map(String::as_str), Some("hard_reset"));
}

#[test]
fn write_needs_a_passed_check_of_the_same_image() {
    let (old, _) = image("0.2.0", 5);
    let (a, ma) = image("0.3.0", 6);
    let (b, mb) = image("0.3.1", 7);
    let chip = FakeChip::unit(MAC, &old);
    let (a, b) = (
        check_image(a, Some(&ma), 1).unwrap(),
        check_image(b, Some(&mb), 1).unwrap(),
    );
    let mut s = connected(&chip);
    assert!(s.write(&a, &mut |_, _| {}).is_err(), "no check yet");
    s.check(&expect(&chip), &a)
        .map_err(|e| format!("{e:?}"))
        .unwrap();
    assert!(
        s.write(&b, &mut |_, _| {}).is_err(),
        "checked for another image"
    );
    assert!(!chip.calls().iter().any(|c| c.starts_with("write_region")));
    s.leave_in_downloader();
}

#[test]
fn the_check_refuses_another_mac_and_another_boot_region() {
    let (old, _) = image("0.2.0", 8);
    let (new, m) = image("0.3.0", 9);
    let chip = FakeChip::unit(MAC, &old);
    let checked = check_image(new, Some(&m), 1).unwrap();
    // fw-flash: the contract's order (fixtures/device_cases.json): K6-K10 all evaluated, then stop before any flash
    // read, so another MAC is refused alone and the boot region is checked only for the right chip.
    let mut e = expect(&chip);
    e.mac = "a0:b1:c2:d4:e5:f7".into();
    e.boot_region_sha256 = VENDOR_BOOT_REGION_SHA256; // the fake's boot region is a stand-in
    match connected(&chip).check(&e, &checked) {
        Err(Stop::Refused(r)) => {
            assert_eq!(r.iter().map(|r| r.kind).collect::<Vec<_>>(), ["device_mac"])
        }
        other => panic!("{other:?}"),
    }
    let mut e = expect(&chip);
    e.boot_region_sha256 = VENDOR_BOOT_REGION_SHA256;
    match connected(&chip).check(&e, &checked) {
        Err(Stop::Refused(r)) => {
            assert_eq!(
                r.iter().map(|r| r.kind).collect::<Vec<_>>(),
                ["boot_region"]
            )
        }
        other => panic!("{other:?}"),
    }
    let mut ok = expect(&chip);
    ok.mac = "A0:B1:C2:d4:e5:f6".into(); // separators and case do not matter
    assert!(connected(&chip).check(&ok, &checked).is_ok());
}

#[test]
fn read_installed_is_none_for_a_slot_that_is_not_m80fw() {
    let stock = fake::app_image("smartKeyboard", "0.13.4", elf(10));
    for installed in [stock, vec![], vec![0xE9, 0, 0, 0]] {
        let chip = FakeChip::unit(MAC, &installed);
        let got = connected(&chip)
            .read_installed(&mut |_, _| {})
            .map_err(|e| format!("{e:?}"))
            .unwrap();
        assert_eq!(got, None);
    }
}

#[test]
fn the_stub_can_never_reach_a_device() {
    // fw-flash: the finished crate refuses a console SystemPorts did not open, and SystemPorts refuses everything
    // (before listing or opening anything) until the process enabled real devices, which no test does.
    let err = EspflashConnector.connect(Box::new(Opened)).unwrap_err();
    assert!(
        matches!(&err, FlashError::Other(m) if m.starts_with("refused: the console was not opened by SystemPorts")),
        "{err:?}"
    );
    let entry = fake::console_entry("/dev/m80-flash-test-no-such-port", None);
    let err = SystemPorts.open_console(&entry).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
    assert!(
        err.to_string().contains("real devices are not enabled"),
        "{err}"
    );
    assert!(!m80_flash::real_devices_enabled());
}

fn run_catch(
    ports: &FakePorts,
    chip: &FakeChip,
    clock: &FakeClock,
    cancel: bool,
) -> (CatchOutcome, Vec<CatchEvent>) {
    let mut events = vec![];
    let out = catch_once(
        ports,
        &FakeConnector::new(chip),
        clock,
        &AtomicBool::new(cancel),
        &mut |e| events.push(e),
    );
    (out, events)
}

#[test]
fn the_catch_opens_the_console_that_appears_once() {
    let clock = FakeClock::new();
    let chip = FakeChip::unit(MAC, &[]);
    let ports = FakePorts::new(&clock);
    ports.keyboard("/dev/cu.usbmodem21401", Some(Duration::from_secs(2)));
    ports.console(
        "/dev/cu.usbmodem21401",
        Some(MAC),
        Duration::from_secs(5),
        Some(Duration::from_secs(1)),
    );
    let (out, events) = run_catch(&ports, &chip, &clock, false);
    assert!(matches!(out, CatchOutcome::Caught(_)), "{out:?}");
    assert_eq!(
        events[..4],
        [
            CatchEvent::WaitingUnplug,
            CatchEvent::Gone,
            CatchEvent::WaitingPlug,
            CatchEvent::Appeared {
                path: "/dev/cu.usbmodem21401".into()
            }
        ]
    );
    assert!(matches!(events[4], CatchEvent::ResetSent { .. }));
    assert_eq!(ports.opened(), ["/dev/cu.usbmodem21401"]);
    let t = clock.elapsed();
    assert!(
        t >= Duration::from_secs(5) && t < Duration::from_millis(5_020),
        "opened at first sight: {t:?}"
    );
}

#[test]
fn the_catch_reports_why_it_did_not_catch() {
    let chip = FakeChip::unit(MAC, &[]);
    // never appeared: 60 s after the bus went quiet
    let clock = FakeClock::new();
    let ports = FakePorts::new(&clock);
    assert!(matches!(
        run_catch(&ports, &chip, &clock, false).0,
        CatchOutcome::NeverAppeared
    ));
    assert!(clock.elapsed() >= Duration::from_secs(60));
    // two consoles
    let clock = FakeClock::new();
    let ports = FakePorts::new(&clock);
    ports.console("/dev/a", None, Duration::from_secs(1), None);
    ports.console("/dev/b", None, Duration::from_secs(1), None);
    let (out, _) = run_catch(&ports, &chip, &clock, false);
    assert!(matches!(out, CatchOutcome::TwoConsoles), "{out:?}");
    // still plugged: the keyboard never leaves
    let clock = FakeClock::new();
    let ports = FakePorts::new(&clock);
    ports.keyboard("/dev/k", None);
    assert!(matches!(
        run_catch(&ports, &chip, &clock, false).0,
        CatchOutcome::StillPlugged
    ));
    // cancelled
    let clock = FakeClock::new();
    let ports = FakePorts::new(&clock);
    assert!(matches!(
        run_catch(&ports, &chip, &clock, true).0,
        CatchOutcome::Cancelled
    ));
    assert!(chip.calls().is_empty(), "nothing connected");
}

#[test]
fn the_fake_bus_refuses_what_is_not_a_present_console() {
    let clock = FakeClock::new();
    let ports = FakePorts::new(&clock);
    ports.keyboard("/dev/k", None);
    let link = ports
        .list()
        .unwrap()
        .into_iter()
        .find(|e| e.path == "/dev/k")
        .unwrap();
    assert!(
        ports.open_console(&link).is_err(),
        "303a:4001 is never opened"
    );
    let gone: PortEntry = fake::console_entry("/dev/c", None);
    assert!(ports.open_console(&gone).is_err(), "not on the bus");
    assert!(ports.opened().is_empty());
}

/// Base64 (standard alphabet, padded), for the fixtures' images.
fn unbase64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("not base64: {c}"),
    };
    let mut out = vec![];
    for chunk in s.as_bytes().chunks(4) {
        let n = chunk.iter().filter(|&&c| c != b'=').count();
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= u32::from(if c == b'=' { 0 } else { val(c) }) << (18 - 6 * i);
        }
        out.extend_from_slice(&acc.to_be_bytes()[1..n]);
    }
    out
}

/// The contract's image cases that only the stub's rules decide (I1 is a recipe; the stub checks no I2–I6, I8):
/// every one gives the fixture's refusal kinds and `manifest_fields`, and the good ones are accepted as listed.
#[test]
fn the_contracts_image_cases_the_stub_decides() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/contracts/fw-update/fixtures/image_cases.json"
    );
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let names = [
        "good",
        "good_unknown_manifest_key",
        "no_manifest",
        "manifest_sha",
        "manifest_sha_upper",
        "manifest_size",
    ];
    let mut seen = 0;
    for c in doc["cases"].as_array().unwrap() {
        if !names.contains(&c["name"].as_str().unwrap()) {
            continue;
        }
        seen += 1;
        let bytes = unbase64(c["image_b64"].as_str().unwrap());
        let m = (!c["manifest"].is_null()).then(|| Manifest(c["manifest"].clone()));
        let want: Vec<&str> = c["expected"]["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap())
            .collect();
        match check_image(bytes.clone(), m.as_ref(), 1) {
            Ok(img) => {
                assert!(want.is_empty(), "{}: accepted", c["name"]);
                let acc = &c["expected"]["accepted"];
                assert_eq!(hex(&img.sha256()), acc["sha256"].as_str().unwrap());
                assert_eq!(img.manifest().build(), acc["build"].as_str());
                assert_eq!(
                    img.image().desc.as_ref().unwrap().version,
                    acc["version"].as_str().unwrap()
                );
                assert_eq!((img.image().min_rev, img.image().max_rev), (0, 199));
            }
            Err(r) => {
                assert_eq!(
                    r.iter().map(|r| r.kind).collect::<Vec<_>>(),
                    want,
                    "{}",
                    c["name"]
                );
                if let Some(fields) = c["expected"]["manifest_fields"].as_array() {
                    let fields: Vec<&str> = fields.iter().map(|f| f.as_str().unwrap()).collect();
                    assert_eq!(
                        r[0].detail,
                        format!("differs: {}", fields.join(", ")),
                        "{}",
                        c["name"]
                    );
                }
            }
        }
    }
    assert_eq!(seen, names.len());
}
