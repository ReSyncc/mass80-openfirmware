//! TIME_SET payloads from the host clock.
//!
//! `tz` carries a **POSIX TZ rule** (e.g. `MST7MDT,M3.2.0,M11.1.0`) when the host can provide one,
//! because the device firmware applies POSIX rules (DST included) but ignores IANA names, falling
//! back to the fixed `tz_min` offset. Sources, in order:
//!
//! 1. `$TZ` if it is already a POSIX rule;
//! 2. the footer of the TZif file for the zone (`$TZ` naming a zone, else `/etc/localtime`) —
//!    TZif v2+ files end with `\n<POSIX rule>\n` (RFC 8536 §3.3);
//! 3. the IANA zone name (Windows, or unusual systems) — the device then uses `tz_min`, which the
//!    hourly re-sync keeps correct across DST changes within an hour.

use m80_proto::chan::control::TimeSet;

/// The current wall-clock time, local UTC offset and time-zone rule.
pub fn current() -> TimeSet {
    let now = chrono::Local::now();
    TimeSet {
        unix_ms: now.timestamp_millis().max(0) as u64,
        tz_min: now.offset().local_minus_utc() / 60,
        tz: posix_tz().or_else(|| {
            iana_time_zone::get_timezone()
                .ok()
                .filter(|s| !s.is_empty())
        }),
    }
}

/// Extracts the POSIX TZ rule from a TZif (v2+) file's footer.
pub fn tzif_footer(data: &[u8]) -> Option<String> {
    if data.len() < 6 || &data[..4] != b"TZif" || data[4] < b'2' {
        return None;
    }
    let body = data.strip_suffix(b"\n")?;
    let start = body.iter().rposition(|&b| b == b'\n')? + 1;
    let rule = std::str::from_utf8(&body[start..]).ok()?;
    looks_like_posix_tz(rule).then(|| rule.to_owned())
}

/// Plausibility check for a POSIX TZ rule: printable ASCII, starts with a zone abbreviation
/// (letters or `<...>`) and contains an offset digit.
pub fn looks_like_posix_tz(s: &str) -> bool {
    let basic = !s.is_empty()
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_graphic())
        && (s.starts_with('<') || s.as_bytes()[0].is_ascii_alphabetic())
        && s.bytes().any(|b| b.is_ascii_digit());
    // `/` only appears in transition times after a `,` (",M3.5.0/3"), never in a zone name
    // ("America/Denver").
    let slash_ok = s.find('/').is_none_or(|i| s[..i].contains(','));
    basic && slash_ok
}

#[cfg(unix)]
fn posix_tz() -> Option<String> {
    posix_tz_from(std::env::var("TZ").ok().as_deref())
}

/// The POSIX rule for a `$TZ` value (`None` = unset → `/etc/localtime`).
#[cfg(unix)]
fn posix_tz_from(tz_env: Option<&str>) -> Option<String> {
    let from_file = |p: &std::path::Path| std::fs::read(p).ok().and_then(|d| tzif_footer(&d));
    if let Some(tz) = tz_env {
        let tz = tz.trim_start_matches(':');
        if !tz.is_empty() {
            if tz.starts_with('/') {
                return from_file(std::path::Path::new(tz));
            }
            for base in ["/usr/share/zoneinfo", "/var/db/timezone/zoneinfo"] {
                if let Some(r) = from_file(&std::path::Path::new(base).join(tz)) {
                    return Some(r);
                }
            }
            // A rule like "CET-1CEST,M3.5.0,M10.5.0/3" contains '/' only after a ','; IANA names
            // ("Europe/Berlin") are rejected by looks_like_posix_tz.
            if looks_like_posix_tz(tz) {
                return Some(tz.to_owned());
            }
            return None;
        }
    }
    from_file(std::path::Path::new("/etc/localtime"))
}

#[cfg(not(unix))]
fn posix_tz() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_time_is_sane() {
        let t = current();
        let sys = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert!(t.unix_ms.abs_diff(sys) < 5_000);
        assert!((-720..=840).contains(&t.tz_min), "{}", t.tz_min);
    }

    #[test]
    fn tzif_footer_parsing() {
        let mut f = b"TZif2".to_vec();
        f.extend_from_slice(&[0u8; 40]);
        f.extend_from_slice(b"\nCET-1CEST,M3.5.0,M10.5.0/3\n");
        assert_eq!(
            tzif_footer(&f).as_deref(),
            Some("CET-1CEST,M3.5.0,M10.5.0/3")
        );
        let mut v1 = f.clone();
        v1[4] = 0;
        assert_eq!(tzif_footer(&v1), None, "v1 files have no footer");
        assert_eq!(tzif_footer(b"nope"), None);
        let mut utc = b"TZif2".to_vec();
        utc.extend_from_slice(b"\0\0\nUTC0\n");
        assert_eq!(tzif_footer(&utc).as_deref(), Some("UTC0"));
        let mut odd = b"TZif3".to_vec();
        odd.extend_from_slice(b"\n<+0530>-5:30\n");
        assert_eq!(tzif_footer(&odd).as_deref(), Some("<+0530>-5:30"));
    }

    #[test]
    fn posix_rule_plausibility() {
        for ok in [
            "UTC0",
            "EST5EDT,M3.2.0,M11.1.0",
            "<-03>3",
            "CET-1CEST,M3.5.0,M10.5.0/3",
        ] {
            assert!(looks_like_posix_tz(ok), "{ok}");
        }
        for bad in ["", "America/Denver", "UTC", "a b1"] {
            assert!(!looks_like_posix_tz(bad), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn tz_env_rules_are_passed_through() {
        // POSIX rules in $TZ, including transition times with '/', are sent as-is (this used to
        // drop every rule containing '/').
        for rule in [
            "CET-1CEST,M3.5.0,M10.5.0/3",
            "JST-9",
            "<+0530>-5:30",
            ":JST-9",
        ] {
            assert_eq!(
                posix_tz_from(Some(rule)).as_deref(),
                Some(rule.trim_start_matches(':')),
                "{rule}"
            );
        }
        assert_eq!(posix_tz_from(Some("No/Such_Zone")), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn local_zone_has_a_posix_rule_on_macos() {
        if std::env::var_os("TZ").is_none() {
            let r = posix_tz().expect("/etc/localtime footer");
            assert!(looks_like_posix_tz(&r), "{r}");
        }
    }
}
