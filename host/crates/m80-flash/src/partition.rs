//! The device's partition table (K12), read from its own flash at 0x8000 (inside the boot region). The port of
//! `tools/hw/hw_espimage.parse_partition_table`, with the rule of `fixtures/device_cases.json` (`device_check`):
//! the `factory` app partition (type 0, subtype 0) at [`APP_OFFSET`] of [`APP_MAX`] bytes, and nothing else claiming
//! any of `[APP_OFFSET, APP_OFFSET + APP_MAX)`.
use super::{Refusal, APP_MAX, APP_OFFSET};

/// One entry of an ESP-IDF partition table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub label: String,
    pub ptype: u8,
    pub subtype: u8,
    pub offset: u32,
    pub size: u32,
}

const ENTRY: usize = 32;
const TABLE_MAX: usize = 0xC00;

/// The entries of a table (32-byte entries of magic 0x50AA; the 0xEBEB MD5 entry is skipped; an all-0xFF entry
/// ends it). Err for a bad magic or an empty table.
pub fn parse(table: &[u8]) -> Result<Vec<Partition>, String> {
    let mut parts = vec![];
    let (entries, _) = table[..table.len().min(TABLE_MAX)].as_chunks::<ENTRY>();
    for (i, e) in entries.iter().enumerate() {
        if e.iter().all(|&b| b == 0xFF) {
            break;
        }
        match u16::from_le_bytes([e[0], e[1]]) {
            0xEBEB => continue,
            0x50AA => {}
            m => {
                return Err(format!(
                    "bad partition entry magic 0x{m:04x} at +0x{:x}",
                    i * ENTRY
                ))
            }
        }
        let w = |at: usize| u32::from_le_bytes([e[at], e[at + 1], e[at + 2], e[at + 3]]);
        let label_end = e[12..28].iter().position(|&c| c == 0).unwrap_or(16);
        parts.push(Partition {
            label: String::from_utf8_lossy(&e[12..12 + label_end]).into_owned(),
            ptype: e[2],
            subtype: e[3],
            offset: w(4),
            size: w(8),
        });
    }
    if parts.is_empty() {
        return Err("the partition table is empty".into());
    }
    Ok(parts)
}

/// K12 on parsed entries: `Ok((offset, size))` of the `factory` partition when it is at [`APP_OFFSET`], exactly
/// [`APP_MAX`] bytes, and no other entry overlaps the app slot; else the `partition_table` refusal.
pub fn check_factory(parts: &[Partition]) -> Result<(u32, u32), Refusal> {
    let is_factory = |p: &Partition| p.ptype == 0 && p.subtype == 0 && p.offset == APP_OFFSET;
    let slot_end = u64::from(APP_OFFSET) + u64::from(APP_MAX);
    let factory: Vec<&Partition> = parts.iter().filter(|p| is_factory(p)).collect();
    let overlap: Vec<&Partition> = parts
        .iter()
        .filter(|p| {
            !is_factory(p)
                && u64::from(p.offset) < slot_end
                && u64::from(p.offset) + u64::from(p.size) > u64::from(APP_OFFSET)
        })
        .collect();
    let refuse = |d: String| Err(Refusal::new("partition_table", d));
    match factory.as_slice() {
        [] => refuse(format!(
            "no factory app partition at 0x{APP_OFFSET:x} (entries: {})",
            describe(parts)
        )),
        [f] if f.size != APP_MAX => refuse(format!(
            "factory is 0x{:x}+0x{:x}, expected 0x{APP_OFFSET:x}+0x{APP_MAX:x}",
            f.offset, f.size
        )),
        [_] if !overlap.is_empty() => refuse(format!(
            "these claim part of the app slot too: {}",
            overlap
                .iter()
                .map(|p| format!("{} 0x{:x}+0x{:x}", p.label, p.offset, p.size))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        [f] => Ok((f.offset, f.size)),
        _ => refuse(format!(
            "{} factory entries at 0x{APP_OFFSET:x}",
            factory.len()
        )),
    }
}

/// K12 on the table's bytes (as read from 0x8000).
pub fn factory_of(table: &[u8]) -> Result<(u32, u32), Refusal> {
    let parts = parse(table).map_err(|e| Refusal::new("partition_table", e))?;
    check_factory(&parts)
}

fn describe(parts: &[Partition]) -> String {
    parts
        .iter()
        .map(|p| {
            format!(
                "{} {}/0x{:02x} 0x{:x}+0x{:x}",
                p.label, p.ptype, p.subtype, p.offset, p.size
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The binary form of `parts` (with the MD5 entry), padded with 0xFF to 0xC00 bytes: what `gen_esp32part.py` writes.
pub fn encode(parts: &[Partition]) -> Vec<u8> {
    use md5::{Digest, Md5};
    let mut t = Vec::with_capacity(TABLE_MAX);
    for p in parts {
        t.extend_from_slice(&[0xAA, 0x50, p.ptype, p.subtype]);
        t.extend_from_slice(&p.offset.to_le_bytes());
        t.extend_from_slice(&p.size.to_le_bytes());
        let mut l = [0u8; 16];
        let n = p.label.len().min(15);
        l[..n].copy_from_slice(&p.label.as_bytes()[..n]);
        t.extend_from_slice(&l);
        t.extend_from_slice(&0u32.to_le_bytes());
    }
    let md5: [u8; 16] = Md5::digest(&t).into();
    t.extend_from_slice(&[0xEB, 0xEB]);
    t.extend_from_slice(&[0xFF; 14]);
    t.extend_from_slice(&md5);
    t.resize(TABLE_MAX, 0xFF);
    t
}

/// The vendor's table, as on the unit (`re/FINDINGS.md` §7; `fixtures/device_cases.json` `vendor_partition_table`).
pub fn vendor_table() -> Vec<Partition> {
    [
        ("nvs", 1, 0x02, 0x9000, 0x6000),
        ("phy_init", 1, 0x01, 0xF000, 0x1000),
        ("factory", 0, 0x00, 0x1_0000, 0x50_0000),
        ("storage", 1, 0x82, 0x51_0000, 0x10_0000),
        ("coredump", 1, 0x03, 0x61_0000, 0x1_0000),
    ]
    .into_iter()
    .map(|(label, ptype, subtype, offset, size)| Partition {
        label: label.into(),
        ptype,
        subtype,
        offset,
        size,
    })
    .collect()
}
