//! Helpers shared by the test files (each `tests/*.rs` is its own binary and uses a part of them).
#![allow(dead_code)]
use m80_flash::fake::{self, FakeChip, FakeClock, FakeConnector};
use m80_flash::image::{check_image, CheckedImage, Manifest};
use m80_flash::ports::ConsolePort;
use m80_flash::{Clock, Connector, Expect, Session};

pub const MAC: &str = "a0b1c2d4e5f6";

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn elf(n: u8) -> [u8; 32] {
    let mut e = [0u8; 32];
    for (i, b) in e.iter_mut().enumerate() {
        *b = n.wrapping_add(i as u8);
    }
    e
}

/// A synthetic m80fw image of `version` and its preflight manifest.
pub fn image(version: &str, n: u8) -> (Vec<u8>, Manifest) {
    let bytes = fake::app_image("m80fw", version, elf(n));
    let m = fake::manifest(&bytes);
    (bytes, m)
}

/// A checked synthetic image of about `extra` bytes.
pub fn checked_sized(version: &str, n: u8, extra: usize) -> CheckedImage {
    let bytes = fake::app_image_sized("m80fw", version, elf(n), extra);
    let m = fake::manifest(&bytes);
    check_image(bytes, Some(&m), 1).expect("a good synthetic image")
}

pub fn checked(version: &str, n: u8) -> CheckedImage {
    let (bytes, m) = image(version, n);
    check_image(bytes, Some(&m), 1).expect("a good synthetic image")
}

pub fn expect(chip: &FakeChip) -> Expect {
    Expect {
        mac: MAC.into(),
        revision: Some(103),
        boot_region_sha256: chip.boot_region_sha256(),
        allow_unknown_app: false,
    }
}

#[derive(Debug)]
pub struct Opened;
impl ConsolePort for Opened {}

/// A session on `chip` (connected through the fake connector at once on `clock`).
pub fn session_on(chip: &FakeChip, clock: &FakeClock) -> Result<Session, m80_flash::Stop> {
    let (flasher, at) = FakeConnector::new(chip)
        .connect_at(Box::new(Opened))
        .expect("the fake connects");
    Session::start(flasher, clock, at.unwrap_or_else(|| clock.now()))
}

pub fn session(chip: &FakeChip) -> Session {
    let clock = FakeClock::new();
    let chip = chip.clone().on_clock(&clock);
    session_on(&chip, &clock)
        .map_err(|e| format!("{e:?}"))
        .expect("started")
}

/// Base64 (standard alphabet, padded), for the fixtures' images.
pub fn unbase64(s: &str) -> Vec<u8> {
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

/// A fixture of the contract, parsed.
pub fn fixture(name: &str) -> serde_json::Value {
    let path = format!(
        "{}/../../../docs/contracts/fw-update/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub fn kinds(r: &[m80_flash::Refusal]) -> Vec<&'static str> {
    r.iter().map(|r| r.kind).collect()
}

pub fn stop_kinds(s: &m80_flash::Stop) -> Vec<&'static str> {
    s.kinds(false)
}

/// The `write_region` calls the chip saw.
pub fn writes(chip: &FakeChip) -> Vec<String> {
    chip.calls()
        .into_iter()
        .filter(|c| c.starts_with("write_region"))
        .collect()
}
