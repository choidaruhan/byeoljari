//! Normalization, keys, and ids for labeling search traffic.
//!
//! Everything here is pure: no I/O, no clock, no environment access.

// Storage and CLI wiring land in later steps; drop this once they use the helpers.
#![allow(dead_code)]

/// Collapse runs of whitespace and lowercase, so the same query has one key.
pub fn normalize_query(q: &str) -> String {
    q.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// FNV-1a 64-bit hash, stable across releases and platforms.
pub fn fnv1a64(s: &str) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for byte in s.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Key for a query under a command, or under `legacy` when none was given.
pub fn query_key(command: Option<&str>, q: &str) -> String {
    format!(
        "{}:{:016x}",
        command.unwrap_or("legacy"),
        fnv1a64(&normalize_query(q))
    )
}

/// Identifier for a logged search event.
pub fn new_event_id(nanos: u128, pid: u32) -> String {
    format!("q-{nanos:x}-{pid:x}")
}

/// Identifier for a label attached to an event.
pub fn new_label_id(nanos: u128, pid: u32) -> String {
    format!("l-{nanos:x}-{pid:x}")
}

/// Format seconds since the Unix epoch as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc_rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (hour, minute, second) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Convert days since 1970-01-01 into a proleptic Gregorian date.
///
/// Howard Hinnant's `civil_from_days`: shift the epoch to 0000-03-01 so leap
/// days land at the end of the 400-year cycle, then undo the shift.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_collapses_case_and_whitespace() {
        assert_eq!(normalize_query("  Review   JWT "), "review jwt");
        assert_eq!(normalize_query("a\tb\nc"), "a b c");
    }

    #[test]
    fn fnv1a64_matches_known_vectors() {
        assert_eq!(fnv1a64(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn query_key_is_prefixed_and_normalized() {
        assert_eq!(
            query_key(Some("find"), "Review  JWT"),
            format!("find:{:016x}", fnv1a64("review jwt"))
        );
        assert_eq!(
            query_key(None, "Review  JWT"),
            format!("legacy:{:016x}", fnv1a64("review jwt"))
        );
    }

    #[test]
    fn ids_are_prefixed_and_differ_by_input() {
        assert_eq!(new_event_id(1, 2), "q-1-2");
        assert_eq!(new_label_id(1, 2), "l-1-2");
        assert_ne!(new_event_id(1, 2), new_event_id(2, 2));
    }

    #[test]
    fn utc_rfc3339_formats_known_timestamps() {
        assert_eq!(utc_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_rfc3339(1796788719), "2026-12-09T03:58:39Z");
    }
}

