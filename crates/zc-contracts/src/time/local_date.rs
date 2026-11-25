//! Port of `apps/zcode-cli/packages/contracts/src/time/local-date.ts`: the local calendar date as
//! `YYYY-MM-DD`.
//!
//! Difference from the TypeScript: a JavaScript `Date` carries the process time zone implicitly
//! (`getFullYear`, `getMonth`, `getDate` read local fields). Rust has no ambient zone, so the
//! function takes the instant as milliseconds since the epoch plus the zone as a function that
//! returns its offset east of UTC, in milliseconds, at a UTC instant (the same shape as the
//! `local_offset_ms` parameter of `zc_json::date::parse_iso_local`).

use zc_json::date::civil_from_days;

const MS_PER_DAY: i64 = 86_400_000;

/// `formatLocalIsoDate(date)`: the local calendar date of `utc_ms` as `YYYY-MM-DD`. The year is
/// printed as JavaScript prints a number (no padding), month and day with two digits.
pub fn format_local_iso_date(utc_ms: i64, local_offset_ms: &dyn Fn(i64) -> i64) -> String {
    let local_ms = utc_ms + local_offset_ms(utc_ms);
    let (year, month, day) = civil_from_days(local_ms.div_euclid(MS_PER_DAY));
    format!("{year}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use zc_json::date::utc_ms;

    use super::*;

    const HOUR: i64 = 3_600_000;

    /// The instant whose wall-clock reading in a fixed-offset zone is the given fields (what
    /// `new Date(y, m - 1, d, h, min, s)` means in that zone).
    fn local_instant(offset_ms: i64, fields: (i64, u32, u32, u32, u32, u32)) -> i64 {
        let (year, month, day, hour, minute, second) = fields;
        utc_ms(year, month, day, hour, minute, second, 0) - offset_ms
    }

    #[test]
    fn formats_the_local_calendar_date_as_yyyy_mm_dd() {
        for offset in [-10 * HOUR, -5 * HOUR, 0, 8 * HOUR, 14 * HOUR] {
            let at = local_instant(offset, (2026, 5, 5, 2, 46, 0));
            assert_eq!(format_local_iso_date(at, &|_| offset), "2026-05-05");
        }
    }

    #[test]
    fn uses_local_date_fields_instead_of_utc_slicing() {
        for offset in [-10 * HOUR, 0, 8 * HOUR, 14 * HOUR] {
            let at = local_instant(offset, (2026, 1, 2, 0, 30, 0));
            assert_eq!(format_local_iso_date(at, &|_| offset), "2026-01-02");
        }
        // 2026-01-01T23:30Z is already January 2nd at UTC+8 and still January 1st at UTC-5.
        let at = utc_ms(2026, 1, 1, 23, 30, 0, 0);
        assert_eq!(format_local_iso_date(at, &|_| 8 * HOUR), "2026-01-02");
        assert_eq!(format_local_iso_date(at, &|_| -5 * HOUR), "2026-01-01");
    }

    #[test]
    fn years_are_printed_like_javascript_numbers() {
        let at = utc_ms(999, 3, 4, 12, 0, 0, 0);
        assert_eq!(format_local_iso_date(at, &|_| 0), "999-03-04");
    }
}
