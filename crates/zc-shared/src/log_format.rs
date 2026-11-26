//! Port of `packages/shared/src/log-format.ts`: log formatting tools.
//!
//! The unified timestamp and log prefix format used by every process (main / host / server /
//! renderer). Pure functions.
//!
//! A `Date` is epoch milliseconds here; the local time zone is `zc_libs::tz::Tz::local()`
//! (what `getHours()` and friends read).

use std::time::{SystemTime, UNIX_EPOCH};

use zc_libs::tz::Tz;

/// Formats a timestamp as `"YYYY-MM-DD HH:mm:ss.mmm"` in local time. `date` defaults to now.
pub fn format_timestamp(date: Option<i64>) -> String {
    let ms = date.unwrap_or_else(now_ms);
    let civil = Tz::local().civil_at(ms);
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        civil.year,
        civil.month,
        civil.day,
        civil.hour,
        civil.minute,
        civil.second,
        civil.millisecond
    )
}

/// Builds the log prefix, one format for all:
/// with a pid: `"[YYYY-MM-DD HH:mm:ss.mmm] [pid:12345] [source]"`,
/// without: `"[YYYY-MM-DD HH:mm:ss.mmm] [source]"`.
///
/// Processes pass their pid; browser code passes none.
pub fn format_log_prefix(source: &str, pid: Option<u32>) -> String {
    let ts = format_timestamp(None);
    let pid_part = pid.map(|pid| format!(" [pid:{pid}]")).unwrap_or_default();
    format!("[{ts}]{pid_part} [{source}]")
}

/// `Date.now()`.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_uses_the_local_offset_and_pads_every_field() {
        let ms = 1_700_000_000_007;
        let offset_ms = i64::from(Tz::local().offset_at(ms)) * 1000;
        let wall = ms + offset_ms;
        let days = wall.div_euclid(86_400_000);
        let (year, month, day) = zc_json::date::civil_from_days(days);
        let in_day = wall.rem_euclid(86_400_000);
        let expected = format!(
            "{year}-{month:02}-{day:02} {:02}:{:02}:{:02}.007",
            in_day / 3_600_000,
            in_day / 60_000 % 60,
            in_day / 1000 % 60
        );
        assert_eq!(format_timestamp(Some(ms)), expected);
    }

    #[test]
    fn prefix_has_the_pid_only_when_given() {
        let with_pid = format_log_prefix("host", Some(12345));
        assert!(with_pid.starts_with('['));
        assert!(with_pid.ends_with("] [pid:12345] [host]"));
        assert_eq!(
            with_pid.len(),
            "[YYYY-MM-DD HH:mm:ss.mmm] [pid:12345] [host]".len()
        );
        let without = format_log_prefix("renderer", None);
        assert!(without.ends_with("] [renderer]"));
        assert!(!without.contains("pid"));
    }
}
