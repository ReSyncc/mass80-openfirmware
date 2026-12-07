//! The guard's one sequence (README "The job", `connecting` to `verifying`; FU-S1 `Session`): connect → watchdogs off
//! → check (K6–K13, I9, I10) → [read the installed app] → write the app slot → verify → hard reset, or leave the chip
//! in the downloader after a failed verify (A6). The port of `tools/hw`'s `EspToolBase.write_flash` (`allowed_writes`)
//! and `flash_app.py`.
use super::image::{self, AppDesc, CheckedImage, PROJECT, STOCK_PROJECT};
use super::timeouts::RESET_TO_WATCHDOGS_OFF;
use super::{
    hex, normal_mac, partition, ChipInfo, Clock, DeviceReport, Expect, FlashError, Flasher,
    Progress, Refusal, SecurityInfo, Stop, APP_MAX, APP_OFFSET, BOOT_REGION, CHIP_ID_ESP32P4,
    FLASH_SIZE, PARTITION_TABLE,
};
use sha2::{Digest, Sha256};
use std::time::Instant;

/// The unit in which the stub writes (`STUB_FLASH_WRITE_SIZE`); the uncompressed path pads the last block with 0xFF
/// to it, and the erase is by 4 KiB sectors: a write of `len` bytes touches `[APP_OFFSET, APP_OFFSET +
/// round_up(len, WRITE_BLOCK))` at most, which must lie inside the `factory` partition too.
pub(crate) const WRITE_BLOCK: u32 = 0x4000;

/// The installed app's header and descriptor: 24-byte header, 8-byte segment header, 256-byte descriptor.
const INSTALLED_HEAD: u32 = 0x20 + 0x100;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Checked {
    sha256: [u8; 32],
    factory: (u32, u32),
    boot_region_sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// Connected, watchdogs off; nothing checked yet.
    Started,
    /// A check refused: only the hard reset (or leaving) is left.
    Refused,
    /// The check passed for this image.
    Checked(Checked),
    /// The write began (`writes` times: 1, or 2 after the one rewrite of A6).
    Written { checked: Checked, writes: u8 },
    /// Written and verified.
    Verified(Checked),
    /// A write or verify failed: only the hard reset (or leaving) is left.
    Failed,
}

/// What is in the app slot (K13), from its header and descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Installed {
    M80fw(AppDesc),
    Stock(AppDesc),
    /// Another project, or no descriptor, or no image at all.
    Unknown(Option<AppDesc>),
}

/// The guard: the only sequence there is. connect → (watchdogs off inside) → check → \[read_installed\] → write →
/// verify → hard_reset | leave_in_downloader. `write` is refused unless `check` passed for the same image; it writes
/// `[APP_OFFSET, APP_OFFSET + len)` only, and only when that lies inside the device's factory partition and
/// `APP_MAX` (the port of EspToolBase.write_flash's `allowed_writes`).
#[derive(Debug)]
pub struct Session {
    flasher: Box<dyn Flasher>,
    state: State,
}

fn region_len() -> u32 {
    BOOT_REGION.end - BOOT_REGION.start
}

/// K6–K10 on what the chip says, all of them, in order (`fixtures/device_cases.json`).
fn chip_refusals(chip: &ChipInfo, sec: &SecurityInfo, expect: &Expect) -> Vec<Refusal> {
    let mut out = vec![];
    let name: String = chip
        .chip
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if name != "esp32p4" || sec.chip_id.is_some_and(|id| id != CHIP_ID_ESP32P4) {
        out.push(Refusal::new(
            "device_chip",
            format!("chip {} (security chip id {:?})", chip.chip, sec.chip_id),
        ));
    }
    let mac = normal_mac(&chip.mac);
    if mac.is_none() || mac != normal_mac(&expect.mac) {
        out.push(Refusal::new(
            "device_mac",
            format!("eFuse MAC {:?}, expected {}", chip.mac, expect.mac),
        ));
    }
    if chip.revision == ChipInfo::REVISION_UNKNOWN {
        out.push(Refusal::new(
            "device_revision",
            "the chip revision could not be read",
        ));
    } else if let Some(r) = expect.revision.filter(|&r| r != chip.revision) {
        out.push(Refusal::new(
            "device_revision",
            format!(
                "revision {}, the keyboard record says {}",
                rev(chip.revision),
                rev(r)
            ),
        ));
    }
    if chip.flash_size != FLASH_SIZE {
        out.push(Refusal::new(
            "device_flash_size",
            format!("flash {} bytes, expected {FLASH_SIZE}", chip.flash_size),
        ));
    }
    if sec.flags != 0 || sec.flash_crypt_cnt != 0 {
        out.push(Refusal::new(
            "device_security",
            format!(
                "security flags 0x{:08x}, flash crypt count {}",
                sec.flags, sec.flash_crypt_cnt
            ),
        ));
    }
    out
}

/// `v1.3` for 103.
fn rev(r: u16) -> String {
    format!("v{}.{}", r / 100, r % 100)
}

/// K13's view of the slot from its first bytes.
fn classify(head: &[u8]) -> Installed {
    let Some((nseg, _)) = image::header(head) else {
        return Installed::Unknown(None);
    };
    let first_len = if head.len() >= image::HEADER_LEN + image::SEGMENT_HEADER_LEN {
        image::u32_at(head, image::HEADER_LEN + 4) as usize
    } else {
        0
    };
    let desc = if (1..=16).contains(&nseg) && first_len >= image::APP_DESC_LEN {
        image::parse_desc(&head[image::HEADER_LEN + image::SEGMENT_HEADER_LEN..])
    } else {
        None
    };
    match desc {
        Some(d) if d.project == PROJECT => Installed::M80fw(d),
        Some(d) if d.project == STOCK_PROJECT => Installed::Stock(d),
        other => Installed::Unknown(other),
    }
}

impl Session {
    /// Switches the watchdogs off — the first operation on the flasher (A5) — and stops when that ended later than
    /// [`RESET_TO_WATCHDOGS_OFF`] after `reset_at` (pass the instant the connector reported, or one taken just
    /// before the connect: never later than the reset). On any failure the chip is sent a hard reset (best effort)
    /// and the attempt ends: `watchdog` when too late, else the connection's failure.
    pub fn start(
        mut flasher: Box<dyn Flasher>,
        clock: &dyn Clock,
        reset_at: Instant,
    ) -> Result<Session, Stop> {
        if let Err(e) = flasher.watchdogs_off() {
            let _ = flasher.hard_reset();
            return Err(Stop::Failed(e));
        }
        let after = clock.now().saturating_duration_since(reset_at);
        if after > RESET_TO_WATCHDOGS_OFF {
            tracing::warn!(
                after_ms = after.as_millis() as u64,
                "m80-flash: the watchdogs went off too late"
            );
            let _ = flasher.hard_reset();
            return Err(Stop::Failed(FlashError::tagged(
                "watchdog",
                format!(
                    "the watchdogs went off {} ms after the reset (at most {} ms)",
                    after.as_millis(),
                    RESET_TO_WATCHDOGS_OFF.as_millis()
                ),
            )));
        }
        tracing::info!(
            after_ms = after.as_millis() as u64,
            "m80-flash: watchdogs off"
        );
        Ok(Session {
            flasher,
            state: State::Started,
        })
    }

    /// K6–K13 and I9, I10 (README "The keyboard", `fixtures/device_cases.json`): K6–K10 from what the chip says, all
    /// evaluated, then stop if any failed (no flash is read); K11 and K12 from the boot region, then stop if either
    /// failed; then I9 (the chip's revision within the image's range), I10 (the image fits the device's `factory`)
    /// and K13 (the installed app: m80fw, else `installed_stock`, else `installed_unknown` unless
    /// `expect.allow_unknown_app`). Every refusal leaves only [`Session::hard_reset`].
    pub fn check(&mut self, expect: &Expect, image: &CheckedImage) -> Result<DeviceReport, Stop> {
        if !matches!(self.state, State::Started | State::Checked(_)) {
            return Err(Stop::Failed(FlashError::Other(
                "check refused: the session is past its checks".into(),
            )));
        }
        let chip = self.flasher.chip()?;
        let security = self.flasher.security()?;
        tracing::info!(
            chip = %chip.chip, revision = %rev(chip.revision), mac = %chip.mac, flash_size = chip.flash_size,
            security_flags = security.flags, flash_crypt_cnt = security.flash_crypt_cnt,
            chip_id = ?security.chip_id, "m80-flash: the chip"
        );
        let refusals = chip_refusals(&chip, &security, expect);
        if !refusals.is_empty() {
            return self.refuse(refusals);
        }
        // K11, K12
        let region = self
            .flasher
            .read(BOOT_REGION.start, region_len(), &mut |_, _| {})?;
        if region.len() != region_len() as usize {
            return Err(Stop::Failed(FlashError::Other(format!(
                "short read of the boot region: {} bytes",
                region.len()
            ))));
        }
        let boot_region_sha256: [u8; 32] = Sha256::digest(&region).into();
        tracing::info!(sha256 = %hex(&boot_region_sha256), "m80-flash: the boot region");
        let mut refusals = vec![];
        if boot_region_sha256 != expect.boot_region_sha256 {
            refusals.push(Refusal::new(
                "boot_region",
                format!(
                    "bytes 0x{:x}..0x{:x} have SHA-256 {}, expected {}",
                    BOOT_REGION.start,
                    BOOT_REGION.end,
                    hex(&boot_region_sha256),
                    hex(&expect.boot_region_sha256)
                ),
            ));
        }
        let t = (PARTITION_TABLE.start - BOOT_REGION.start) as usize;
        let table = &region[t..t + (PARTITION_TABLE.end - PARTITION_TABLE.start) as usize];
        let factory = match partition::factory_of(table) {
            Ok(f) => Some(f),
            Err(r) => {
                refusals.push(r);
                None
            }
        };
        let Some(factory) = factory.filter(|_| refusals.is_empty()) else {
            return self.refuse(refusals);
        };
        tracing::info!(
            offset = factory.0,
            size = factory.1,
            "m80-flash: the factory partition"
        );
        // I9, I10, K13
        let img = image.image();
        if !(img.min_rev..=img.max_rev).contains(&chip.revision) {
            refusals.push(Refusal::new(
                "image_revision",
                format!(
                    "the image runs on {}..{}, the chip is {}",
                    rev(img.min_rev),
                    rev(img.max_rev),
                    rev(chip.revision)
                ),
            ));
        }
        let len = image.bytes().len() as u64;
        if len > u64::from(factory.1.min(APP_MAX)) {
            refusals.push(Refusal::new(
                "image_too_large",
                format!("{len} bytes; the factory partition holds {}", factory.1),
            ));
        }
        let head = self
            .flasher
            .read(APP_OFFSET, INSTALLED_HEAD, &mut |_, _| {})?;
        let installed = classify(&head);
        tracing::info!(installed = ?installed, "m80-flash: the installed app");
        let desc = match installed {
            Installed::M80fw(d) => Some(d),
            Installed::Stock(d) => {
                refusals.push(Refusal::new(
                    "installed_stock",
                    format!("the slot holds {} {}", d.project, d.version),
                ));
                Some(d)
            }
            Installed::Unknown(d) => {
                if !expect.allow_unknown_app {
                    refusals.push(Refusal::new(
                        "installed_unknown",
                        match &d {
                            Some(d) => format!("the slot holds project '{}'", d.project),
                            None => "the slot holds no app image that can be read".into(),
                        },
                    ));
                }
                d
            }
        };
        if !refusals.is_empty() {
            return self.refuse(refusals);
        }
        self.state = State::Checked(Checked {
            sha256: image.sha256(),
            factory,
            boot_region_sha256,
        });
        Ok(DeviceReport {
            chip,
            security,
            boot_region_sha256,
            factory,
            installed: desc,
        })
    }

    fn refuse<T>(&mut self, refusals: Vec<Refusal>) -> Result<T, Stop> {
        tracing::warn!(refusals = ?refusals, "m80-flash: refused");
        self.state = State::Refused;
        Err(Stop::Refused(refusals))
    }

    /// The installed app, its own length, when it parses as a valid m80fw image (A4); None otherwise. Reads stay
    /// inside the app slot. Before the write only.
    pub fn read_installed(&mut self, progress: Progress<'_>) -> Result<Option<Vec<u8>>, Stop> {
        if !matches!(self.state, State::Started | State::Checked(_)) {
            return Err(Stop::Failed(FlashError::Other(
                "read_installed refused: the slot was written or the session refused".into(),
            )));
        }
        let head = self
            .flasher
            .read(APP_OFFSET, image::HEADER_LEN as u32, &mut |_, _| {})?;
        let Some((nseg, _)) = image::header(&head) else {
            return Ok(None);
        };
        if !(1..=16).contains(&nseg) {
            return Ok(None);
        }
        let mut off = image::HEADER_LEN as u32;
        for _ in 0..nseg {
            if off + image::SEGMENT_HEADER_LEN as u32 > APP_MAX {
                return Ok(None);
            }
            let sh = self.flasher.read(
                APP_OFFSET + off,
                image::SEGMENT_HEADER_LEN as u32,
                &mut |_, _| {},
            )?;
            let len = image::u32_at(&sh, 4);
            off = match off
                .checked_add(image::SEGMENT_HEADER_LEN as u32)
                .and_then(|o| o.checked_add(len))
            {
                Some(o) if o <= APP_MAX => o,
                _ => return Ok(None),
            };
        }
        let hashed = if head[23] == 1 { 32 } else { 0 };
        let total = image::checksum_at(off as usize) as u32 + 1 + hashed;
        if total > APP_MAX {
            return Ok(None);
        }
        let bytes = self.flasher.read(APP_OFFSET, total, progress)?;
        Ok(match image::parse_app_image(&bytes) {
            Ok(img) if img.desc.as_ref().is_some_and(|d| d.project == PROJECT) => {
                tracing::info!(
                    size = bytes.len(),
                    sha256 = %hex(&Sha256::digest(&bytes)),
                    "m80-flash: read the installed app back"
                );
                Some(bytes)
            }
            _ => None,
        })
    }

    /// The window a write of `len` bytes may touch, or why not: `[APP_OFFSET, APP_OFFSET + len)` written, up to the
    /// next [`WRITE_BLOCK`] padded or erased; all of it inside the checked `factory` partition and `APP_MAX`.
    fn window(factory: (u32, u32), len: usize) -> Result<(), FlashError> {
        let refuse = |why: String| {
            Err(FlashError::Other(format!(
                "write refused: 0x{APP_OFFSET:x}+0x{len:x} {why}"
            )))
        };
        if len == 0 {
            return refuse("is empty".into());
        }
        let len = len as u64;
        let touched = len.div_ceil(u64::from(WRITE_BLOCK)) * u64::from(WRITE_BLOCK);
        let (fo, fs) = (u64::from(factory.0), u64::from(factory.1));
        let slot_end = u64::from(APP_OFFSET) + u64::from(APP_MAX);
        if fo != u64::from(APP_OFFSET) || fs > u64::from(APP_MAX) {
            return refuse(format!(
                "outside the app slot: factory is 0x{fo:x}+0x{fs:x}"
            ));
        }
        if u64::from(APP_OFFSET) + touched > fo + fs || u64::from(APP_OFFSET) + touched > slot_end {
            return refuse(format!(
                "(0x{touched:x} with its last block) does not fit the factory partition 0x{fo:x}+0x{fs:x}"
            ));
        }
        Ok(())
    }

    /// Writes the checked image at [`APP_OFFSET`], nothing else: refused unless [`Session::check`] passed for this
    /// image on this connection, its SHA-256 (computed again now, immediately before the write) is still the one
    /// checked and the manifest's, and it fits the factory partition. Once (a second write is the verify's rewrite).
    pub fn write(
        &mut self,
        image: &CheckedImage,
        progress: Progress<'_>,
    ) -> Result<(), FlashError> {
        let checked = match &self.state {
            State::Checked(c) if c.sha256 == image.sha256() => c.clone(),
            State::Checked(_) => {
                return Err(FlashError::Other(
                    "write refused: the check passed for another image".into(),
                ))
            }
            _ => {
                return Err(FlashError::Other(
                    "write refused: no check passed for this image on this connection".into(),
                ))
            }
        };
        let now: [u8; 32] = Sha256::digest(image.bytes()).into();
        if now != checked.sha256 || image.manifest().sha256() != Some(hex(&now).as_str()) {
            return Err(FlashError::Other(format!(
                "write refused: the image's SHA-256 is {} now, not the one checked",
                hex(&now)
            )));
        }
        Self::window(checked.factory, image.bytes().len())?;
        tracing::info!(
            offset = APP_OFFSET, size = image.bytes().len(), sha256 = %hex(&now),
            "m80-flash: writing the app slot"
        );
        self.state = State::Written { checked, writes: 1 };
        self.flasher
            .write_region(APP_OFFSET, image.bytes(), progress)
            .inspect_err(|_| self.state = State::Failed)
    }

    /// MD5, the byte-for-byte read-back, the boot region again. Err(Refused) on a mismatch: on the first mismatch of
    /// the MD5 or the read-back the image is written once more on the same connection and verified again (A6); a
    /// second mismatch is `verify_failed`, a changed boot region `boot_region` — then leave the chip in the downloader
    /// ([`Session::leave_in_downloader`]). Progress never goes back.
    pub fn verify(&mut self, image: &CheckedImage, progress: Progress<'_>) -> Result<(), Stop> {
        let (checked, mut writes) = match &self.state {
            State::Written { checked, writes } if checked.sha256 == image.sha256() => {
                (checked.clone(), *writes)
            }
            _ => {
                return Err(Stop::Failed(FlashError::Other(
                    "verify refused: this image was not written on this connection".into(),
                )))
            }
        };
        let mut best = 0u64;
        let mut mono = |d: u64, t: u64| {
            if d >= best {
                best = d;
                progress(d, t);
            }
        };
        loop {
            let mismatch = match self.compare(image, &mut mono) {
                Ok(m) => m,
                Err(e) => {
                    self.state = State::Failed;
                    return Err(Stop::Failed(e));
                }
            };
            match mismatch {
                None => break,
                Some(r) if writes < 2 => {
                    tracing::warn!(mismatch = %r.detail, "m80-flash: verify mismatch; writing once more (A6)");
                    writes += 1;
                    self.state = State::Written {
                        checked: checked.clone(),
                        writes,
                    };
                    if let Err(e) =
                        self.flasher
                            .write_region(APP_OFFSET, image.bytes(), &mut |_, _| {})
                    {
                        self.state = State::Failed;
                        return Err(Stop::Failed(e));
                    }
                }
                Some(r) => {
                    tracing::warn!(mismatch = %r.detail, "m80-flash: verify failed after the rewrite");
                    self.state = State::Failed;
                    return Err(Stop::Refused(vec![r]));
                }
            }
        }
        match self.boot_region_again(&checked) {
            Ok(()) => {}
            Err(e) => {
                self.state = State::Failed;
                return Err(e);
            }
        }
        tracing::info!(writes, "m80-flash: written and verified");
        self.state = State::Verified(checked);
        Ok(())
    }

    /// One verify pass: None when the MD5 and then the read-back equal the image's.
    fn compare(
        &mut self,
        image: &CheckedImage,
        progress: Progress<'_>,
    ) -> Result<Option<Refusal>, FlashError> {
        let len = image.bytes().len() as u32;
        let md5 = self.flasher.md5(APP_OFFSET, len)?;
        if md5 != image.md5() {
            return Ok(Some(Refusal::new(
                "verify_failed",
                format!(
                    "MD5 of 0x{APP_OFFSET:x}+0x{len:x} is {}, the image's {}",
                    hex(&md5),
                    hex(&image.md5())
                ),
            )));
        }
        let back = self.flasher.read(APP_OFFSET, len, progress)?;
        if back != image.bytes() {
            let at = back
                .iter()
                .zip(image.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(back.len().min(image.bytes().len()));
            return Ok(Some(Refusal::new(
                "verify_failed",
                format!(
                    "the read-back differs from the image at 0x{:x} (SHA-256 {})",
                    APP_OFFSET as usize + at,
                    hex(&Sha256::digest(&back))
                ),
            )));
        }
        Ok(None)
    }

    fn boot_region_again(&mut self, checked: &Checked) -> Result<(), Stop> {
        let region = self
            .flasher
            .read(BOOT_REGION.start, region_len(), &mut |_, _| {})?;
        let now: [u8; 32] = Sha256::digest(&region).into();
        if now != checked.boot_region_sha256 {
            return Err(Stop::Refused(vec![Refusal::new(
                "boot_region",
                format!(
                    "the boot region's SHA-256 changed to {} (was {})",
                    hex(&now),
                    hex(&checked.boot_region_sha256)
                ),
            )]));
        }
        Ok(())
    }

    /// The boot region read and compared again with what the check found, nothing written: the rehearsal's
    /// `hold_s` (FU-H3: the chip stayed in the downloader, so the watchdogs are off). After a passed check only.
    pub fn recheck_boot_region(&mut self) -> Result<(), Stop> {
        let checked = match &self.state {
            State::Checked(c) | State::Verified(c) => c.clone(),
            _ => {
                return Err(Stop::Failed(FlashError::Other(
                    "recheck refused: no check passed".into(),
                )))
            }
        };
        self.boot_region_again(&checked)
    }

    /// Whether cancelling is still allowed (README "Cancel": up to `checking`; never once the write began).
    pub fn cancellable(&self) -> bool {
        matches!(
            self.state,
            State::Started | State::Refused | State::Checked(_)
        )
    }

    /// Leaves the downloader: the installed (or new) firmware starts.
    pub fn hard_reset(mut self) -> Result<(), FlashError> {
        tracing::info!("m80-flash: hard reset");
        self.flasher.hard_reset()
    }

    /// Closes the port without a reset (A6): dropping the session drops the flasher and its port; the watchdogs are
    /// off, so the chip stays in the downloader for the recovery to find without a catch.
    pub fn leave_in_downloader(self) {
        tracing::info!("m80-flash: leaving the chip in the downloader");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::check_image;
    use crate::{SecurityInfo, VENDOR_BOOT_REGION_SHA256};

    type Writes = std::sync::Arc<std::sync::Mutex<Vec<(u32, usize)>>>;

    /// A flash in memory with the vendor layout's table, whose boot region hash the test passes.
    #[derive(Debug)]
    struct Mem {
        flash: Vec<u8>,
        writes: Writes,
    }
    impl Flasher for Mem {
        fn watchdogs_off(&mut self) -> Result<(), FlashError> {
            Ok(())
        }
        fn chip(&mut self) -> Result<ChipInfo, FlashError> {
            Ok(ChipInfo {
                chip: "ESP32-P4".into(),
                revision: 103,
                mac: "a0b1c2d4e5f6".into(),
                flash_size: FLASH_SIZE,
            })
        }
        fn security(&mut self) -> Result<SecurityInfo, FlashError> {
            Ok(SecurityInfo {
                flags: 0,
                flash_crypt_cnt: 0,
                chip_id: Some(18),
            })
        }
        fn read(&mut self, addr: u32, len: u32, _p: Progress<'_>) -> Result<Vec<u8>, FlashError> {
            Ok(self.flash[addr as usize..(addr + len) as usize].to_vec())
        }
        fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
            Ok(
                <md5::Md5 as md5::Digest>::digest(
                    &self.flash[addr as usize..(addr + len) as usize],
                )
                .into(),
            )
        }
        fn write_region(
            &mut self,
            addr: u32,
            data: &[u8],
            _p: Progress<'_>,
        ) -> Result<(), FlashError> {
            self.writes.lock().unwrap().push((addr, data.len()));
            self.flash[addr as usize..addr as usize + data.len()].copy_from_slice(data);
            Ok(())
        }
        fn hard_reset(&mut self) -> Result<(), FlashError> {
            Ok(())
        }
    }

    fn image() -> CheckedImage {
        let mut desc = vec![0u8; 256];
        desc[..4].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
        desc[16..21].copy_from_slice(b"0.3.0");
        desc[48..53].copy_from_slice(b"m80fw");
        desc[144..176].copy_from_slice(&[7; 32]);
        let mut img = vec![
            0xE9, 1, 2, 0x30, 0, 0, 0xF0, 0x4F, 0xEE, 0, 0, 0, 0x12, 0, 0, 0, 0, 199, 0, 0, 0, 0,
            0, 1,
        ];
        img.extend_from_slice(&0x4FF0_0020u32.to_le_bytes());
        img.extend_from_slice(&(desc.len() as u32).to_le_bytes());
        let sum = desc.iter().fold(0xEFu8, |a, b| a ^ b);
        img.extend_from_slice(&desc);
        let ck = image::checksum_at(img.len());
        img.resize(ck, 0);
        img.push(sum);
        let sha: [u8; 32] = Sha256::digest(&img).into();
        img.extend_from_slice(&sha);
        let m = crate::image::Manifest(serde_json::json!({
            "v": 1, "project": "m80fw", "version": "0.3.0", "build": format!("{}-hw", hex(&[7; 8])),
            "sha256": hex(&Sha256::digest(&img)), "size": img.len(), "chip_id": 18, "rev_min": 0, "rev_max": 199,
            "flash": {"size_mb": 8, "mode": "dio", "freq_mhz": 40}, "proto": 1,
        }));
        check_image(img, Some(&m), 1).unwrap()
    }

    fn session() -> (Session, Expect, Writes) {
        let mut flash = vec![0xFF; FLASH_SIZE as usize];
        let t = PARTITION_TABLE.start as usize;
        flash[t..t + 0xC00].copy_from_slice(&partition::encode(&partition::vendor_table()));
        let boot: [u8; 32] =
            Sha256::digest(&flash[BOOT_REGION.start as usize..BOOT_REGION.end as usize]).into();
        assert_ne!(boot, VENDOR_BOOT_REGION_SHA256);
        let writes = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let mem = Mem {
            flash,
            writes: writes.clone(),
        };
        let s = Session {
            flasher: Box::new(mem),
            state: State::Started,
        };
        let e = Expect {
            mac: "a0b1c2d4e5f6".into(),
            revision: Some(103),
            boot_region_sha256: boot,
            allow_unknown_app: true,
        };
        (s, e, writes)
    }

    /// The image's SHA-256 is computed again immediately before the write: bytes that changed since the check (a
    /// memory fault) are not written.
    #[test]
    fn the_sha256_is_checked_again_immediately_before_the_write() {
        let img = image();
        let (mut s, e, writes) = session();
        s.check(&e, &img).unwrap();
        let mut bytes = img.bytes().to_vec();
        bytes[40] ^= 1;
        let changed = img.with_bytes(bytes);
        assert_eq!(
            changed.sha256(),
            img.sha256(),
            "the papers still say the checked hash"
        );
        let err = s.write(&changed, &mut |_, _| {}).unwrap_err();
        assert!(err.to_string().contains("SHA-256"), "{err}");
        assert!(writes.lock().unwrap().is_empty());
        s.write(&img, &mut |_, _| {}).unwrap();
        assert_eq!(*writes.lock().unwrap(), [(APP_OFFSET, img.bytes().len())]);
    }

    /// The window: the write and its padded last block inside the checked factory partition and the app slot.
    #[test]
    fn the_write_window() {
        let ok = (APP_OFFSET, APP_MAX);
        assert!(Session::window(ok, 1).is_ok());
        assert!(Session::window(ok, APP_MAX as usize).is_ok());
        assert!(Session::window(ok, APP_MAX as usize + 1).is_err());
        assert!(Session::window(ok, 0).is_err());
        assert!(Session::window((APP_OFFSET, 0x30_0000), 0x30_0000).is_ok());
        assert!(Session::window((APP_OFFSET, 0x2F_F000), 0x2F_C000).is_ok());
        assert!(
            Session::window((APP_OFFSET, 0x2F_F000), 0x2F_C001).is_err(),
            "its last 16 KiB block would leave it"
        );
        assert!(Session::window((0x8000, APP_MAX), 0x100).is_err());
        assert!(Session::window((APP_OFFSET, APP_MAX + 0x1000), 0x100).is_err());
    }
}
