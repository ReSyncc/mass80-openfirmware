//! IOReport state residencies → GPU utilisation (pure code; `macos_sys` takes the samples).
//!
//! The `GPU Stats` / `GPU Performance States` / `GPUPH` channel counts, per power state, the time
//! the GPU has spent in it (cumulative, 24 MHz ticks): `OFF` (power-gated, no work) and `P1`..`P15`
//! (running at increasing clocks). Utilisation over an interval = the share of the time difference
//! spent outside `OFF` — "GPU HW active residency" in `powermetrics` terms. It is time-based, like
//! the Windows engine utilisation: a GPU kept awake at its lowest clock counts as busy, so display
//! composition alone gives a few to a few tens of percent. Some chips also report `IDLE`/`DOWN`
//! states, which count as inactive too.

/// One cumulative sample: `(state name, residency)` in channel order.
pub(super) type Residencies = Vec<(String, i64)>;

fn is_inactive(state: &str) -> bool {
    ["OFF", "IDLE", "DOWN"]
        .iter()
        .any(|s| state.eq_ignore_ascii_case(s))
}

/// Active share between two cumulative samples, percent ×10. `None` if the samples do not cover
/// the same states, a counter went backwards (reset) or no time passed.
pub(super) fn active_permille(prev: &[(String, i64)], cur: &[(String, i64)]) -> Option<u32> {
    if prev.len() != cur.len() || cur.is_empty() {
        return None;
    }
    let (mut active, mut total) = (0u128, 0u128);
    for ((pn, pv), (cn, cv)) in prev.iter().zip(cur) {
        if pn != cn {
            return None;
        }
        let d = u128::try_from(cv.checked_sub(*pv)?).ok()?;
        total += d;
        if !is_inactive(cn) {
            active += d;
        }
    }
    if total == 0 {
        return None;
    }
    Some(((active * 1000 + total / 2) / total).min(1000) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two recorded cumulative samples 1 s apart (see the `gpu` tests module for provenance).
    fn recorded(json: &str) -> (Residencies, Residencies) {
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        let sample = |i: usize| -> Residencies {
            let ch = &v["samples"][i][0];
            assert_eq!(ch["group"], "GPU Stats");
            assert_eq!(ch["subgroup"], "GPU Performance States");
            assert_eq!(ch["channel"], "GPUPH");
            ch["states"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| (s[0].as_str().unwrap().to_string(), s[1].as_i64().unwrap()))
                .collect()
        };
        (sample(0), sample(1))
    }

    fn st(v: &[(&str, i64)]) -> Residencies {
        v.iter().map(|(n, r)| (n.to_string(), *r)).collect()
    }

    #[test]
    fn recorded_idle_and_load() {
        let (a, b) = recorded(include_str!("fixtures/m1max_ioreport_idle.json"));
        assert_eq!(active_permille(&a, &b), Some(416));
        let (a, b) = recorded(include_str!("fixtures/m1max_ioreport_load.json"));
        assert_eq!(active_permille(&a, &b), Some(999));
        // The same sample twice: no time passed.
        assert_eq!(active_permille(&a, &a), None);
    }

    #[test]
    fn inactive_states() {
        let a = st(&[("OFF", 0), ("IDLE", 0), ("DOWN", 0), ("P1", 0), ("P2", 0)]);
        let b = st(&[("OFF", 10), ("IDLE", 10), ("DOWN", 10), ("P1", 5), ("P2", 5)]);
        assert_eq!(active_permille(&a, &b), Some(250));
        let all_off = st(&[("OFF", 100), ("P1", 0)]);
        assert_eq!(active_permille(&st(&[("OFF", 0), ("P1", 0)]), &all_off), Some(0));
        let all_on = st(&[("OFF", 0), ("P1", 7)]);
        assert_eq!(active_permille(&st(&[("OFF", 0), ("P1", 0)]), &all_on), Some(1000));
    }

    #[test]
    fn malformed_samples() {
        let a = st(&[("OFF", 10), ("P1", 10)]);
        // Counter reset / wrap.
        assert_eq!(active_permille(&a, &st(&[("OFF", 5), ("P1", 20)])), None);
        // Different state sets.
        assert_eq!(active_permille(&a, &st(&[("OFF", 20), ("P2", 20)])), None);
        assert_eq!(active_permille(&a, &st(&[("OFF", 20)])), None);
        assert_eq!(active_permille(&[], &[]), None);
        // Extreme values do not overflow.
        let lo = st(&[("OFF", i64::MIN), ("P1", 0)]);
        let hi = st(&[("OFF", i64::MAX), ("P1", i64::MAX)]);
        assert_eq!(active_permille(&lo, &hi), None);
        let lo = st(&[("OFF", 0), ("P1", 0)]);
        assert_eq!(active_permille(&lo, &hi), Some(500));
    }
}
