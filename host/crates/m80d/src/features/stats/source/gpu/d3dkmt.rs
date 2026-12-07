//! Windows GPU maths (pure code; `windows_sys` queries the counters).
//!
//! * Utilisation: `D3DKMTQueryStatistics(D3DKMT_QUERYSTATISTICS_NODE)` gives each node (engine:
//!   3D, copy, video decode, compute, ...) its cumulative running time in 100 ns units. Over an
//!   interval, each node's share of the wall time is its utilisation; the adapter's utilisation is
//!   its busiest node, which is what Task Manager shows as the adapter's "GPU" percentage.
//! * Memory: `D3DKMT_QUERYSTATISTICS_SEGMENT` per memory segment; non-aperture segments are the
//!   adapter's dedicated memory (VRAM; a small carve-out on integrated GPUs). Used = resident
//!   bytes, total = commit limit — the "dedicated GPU memory" of Task Manager.
//! * Temperature: NVML, matched to the adapter by PCI bus/device number.
//!
//! The approach (adapter-level D3DKMT queries) is the one System Informer uses; the PDH
//! `GPU Engine(*)` counters were not used because they expand one instance per process × engine
//! on every collection, which is far more work for the same adapter total.

use super::bytes_to_mib;

/// One memory segment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Segment {
    pub(super) commit_limit: u64,
    pub(super) bytes_resident: u64,
    /// Aperture segment (system memory mapped for the GPU), not dedicated memory.
    pub(super) aperture: bool,
}

/// A temperature reported by NVML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NvmlTemp {
    /// The device's PCI (bus, device) number, if NVML reported it.
    pub(super) pci: Option<(u32, u32)>,
    pub(super) celsius: u32,
}

/// Busiest node's share of `elapsed_100ns`, percent ×10. Node counters that are missing in either
/// sample or went backwards are skipped; `None` if no node is usable or no time passed.
pub(super) fn usage_permille(
    prev: &[Option<i64>],
    cur: &[Option<i64>],
    elapsed_100ns: u64,
) -> Option<u32> {
    if elapsed_100ns == 0 || prev.len() != cur.len() {
        return None;
    }
    let elapsed = u128::from(elapsed_100ns);
    prev.iter()
        .zip(cur)
        .filter_map(|(p, c)| u64::try_from(c.as_ref()?.checked_sub(*p.as_ref()?)?).ok())
        .map(|d| ((u128::from(d) * 1000 + elapsed / 2) / elapsed).min(1000) as u32)
        .max()
}

/// Dedicated memory: (resident MiB, commit limit MiB) of the non-aperture segments.
pub(super) fn dedicated_mib(segments: &[Segment]) -> (Option<u32>, Option<u32>) {
    let (mut used, mut total, mut any) = (0u64, 0u64, false);
    for s in segments.iter().filter(|s| !s.aperture) {
        used = used.saturating_add(s.bytes_resident);
        total = total.saturating_add(s.commit_limit);
        any = true;
    }
    if !any {
        return (None, None);
    }
    (
        bytes_to_mib(used as f64),
        bytes_to_mib(total as f64).filter(|t| *t > 0),
    )
}

/// The NVML temperature (°C) of the NVIDIA adapter at PCI `pci` = (bus, device): the device at
/// that address; when an address is unknown on either side, the only NVML device, if there is
/// exactly one (otherwise ambiguous: none).
pub(super) fn nvml_celsius(pci: Option<(u32, u32)>, temps: &[NvmlTemp]) -> Option<u32> {
    if let Some(t) = pci.and_then(|p| temps.iter().find(|t| t.pci == Some(p))) {
        return Some(t.celsius);
    }
    match temps {
        [only] if pci.is_none() || only.pci.is_none() => Some(only.celsius),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic samples shaped like D3DKMT results (no Windows machine was available to record).

    #[test]
    fn busiest_node() {
        // 1 s = 10_000_000 × 100 ns. Node 0 (3D) busy 25 %, node 1 (copy) 2 %, node 2 (video) 60 %.
        let prev = [Some(1_000), Some(50), Some(0)];
        let cur = [Some(2_501_000), Some(200_050), Some(6_000_000)];
        assert_eq!(usage_permille(&prev, &cur, 10_000_000), Some(600));
        // Idle.
        assert_eq!(usage_permille(&prev, &prev, 10_000_000), Some(0));
        // Running time slightly ahead of the wall clock (timer skew) is clamped.
        assert_eq!(usage_permille(&[Some(0)], &[Some(10_000_123)], 10_000_000), Some(1000));
    }

    #[test]
    fn malformed_node_counters() {
        // A failed query or a counter reset skips that node only.
        let prev = [Some(0), None, Some(900)];
        let cur = [Some(1_000_000), Some(5), Some(100)];
        assert_eq!(usage_permille(&prev, &cur, 10_000_000), Some(100));
        assert_eq!(usage_permille(&[None], &[None], 10_000_000), None);
        assert_eq!(usage_permille(&[Some(0)], &[Some(1)], 0), None);
        assert_eq!(usage_permille(&[Some(0)], &[], 10), None);
        assert_eq!(usage_permille(&[], &[], 10), None);
        assert_eq!(usage_permille(&[Some(i64::MIN)], &[Some(i64::MAX)], 1), None);
        assert_eq!(usage_permille(&[Some(0)], &[Some(i64::MAX)], 1), Some(1000));
    }

    #[test]
    fn dedicated_memory() {
        let gib = 1u64 << 30;
        let segs = [
            Segment {
                commit_limit: 8 * gib,
                bytes_resident: gib + gib / 2,
                aperture: false,
            },
            Segment {
                commit_limit: 16 * gib,
                bytes_resident: 3 * gib,
                aperture: true,
            },
            Segment {
                commit_limit: 256 << 20,
                bytes_resident: 0,
                aperture: false,
            },
        ];
        assert_eq!(dedicated_mib(&segs), (Some(1536), Some(8448)));
        // Only aperture segments (or none): no dedicated memory.
        assert_eq!(dedicated_mib(&segs[1..2]), (None, None));
        assert_eq!(dedicated_mib(&[]), (None, None));
        // Absurd values saturate instead of overflowing, and are then rejected.
        let huge = Segment {
            commit_limit: u64::MAX,
            bytes_resident: u64::MAX,
            aperture: false,
        };
        assert_eq!(dedicated_mib(&[huge, huge]), (None, None));
        let empty = Segment::default();
        assert_eq!(dedicated_mib(&[empty]), (Some(0), None));
    }

    #[test]
    fn nvml_matching() {
        let t = |pci, celsius| NvmlTemp { pci, celsius };
        let two = [t(Some((1, 0)), 55), t(Some((2, 0)), 71)];
        assert_eq!(nvml_celsius(Some((2, 0)), &two), Some(71));
        assert_eq!(nvml_celsius(Some((3, 0)), &two), None);
        assert_eq!(nvml_celsius(None, &two), None);
        assert_eq!(nvml_celsius(None, &two[..1]), Some(55));
        // A single device at another address is a different GPU.
        assert_eq!(nvml_celsius(Some((3, 0)), &two[..1]), None);
        // Unknown NVML address, single device: unambiguous.
        assert_eq!(nvml_celsius(Some((3, 0)), &[t(None, 60)]), Some(60));
        assert_eq!(nvml_celsius(Some((3, 0)), &[t(None, 60), t(None, 61)]), None);
        assert_eq!(nvml_celsius(None, &[]), None);
    }
}
