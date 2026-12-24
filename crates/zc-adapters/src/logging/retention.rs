//! Port of `apps/zcode-cli/packages/adapters/src/logging/retention.ts` (204 lines): deleting the
//! daily log files (`zcode-YYYY-MM-DD.jsonl`) older than the retention window, once, a minute
//! after start.
//!
//! Differences: blocking (`std::fs`). A JavaScript `Date` reads its calendar fields in the
//! process zone; here the zone is the option `tz` (`None`: [`Tz::local`], the same `TZ` and
//! `/etc/localtime` rules). `now` is epoch milliseconds. The timer is the clock's `schedule`
//! (`setTimeout` becomes [`Clock::schedule`]); the returned [`Scheduled`] cancels the cleanup
//! when it is dropped, so a host that wants the original's fire-and-forget behaviour calls
//! `detach()` on it (the original's `unref()` only stops the timer from keeping the process
//! alive). The cleanup itself runs on a registry thread, because a timer task must not block.
//! An error summary's `code` is node's errno name (`zc_libs::fsx::io_error_code`); its
//! `message` is the operating system's text, not node's (`EACCES: permission denied, ...`).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};
use zc_libs::tz::Tz;
use zc_rt::{Clock, Scheduled};

/// `LOG_RETENTION_DAYS`.
pub const LOG_RETENTION_DAYS: i64 = 7;
/// `LOG_CLEANUP_STARTUP_DELAY_MS`.
pub const LOG_CLEANUP_STARTUP_DELAY_MS: u64 = 60_000;

const MIN_RETENTION_DAYS: i64 = 1;

/// `LogRetentionCleanupOptions`.
#[derive(Clone, Default)]
pub struct LogRetentionCleanupOptions {
    pub log_dir: String,
    pub logger: Option<Arc<dyn Logger>>,
    /// Epoch milliseconds; `None` is the current time.
    pub now: Option<i64>,
    pub retention_days: Option<f64>,
    /// The zone of the calendar dates; `None` is [`Tz::local`].
    pub tz: Option<Tz>,
}

/// `"completed" | "failed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogRetentionCleanupStatus {
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
}

/// `LogRetentionCleanupResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRetentionCleanupResult {
    pub cutoff_date: String,
    pub deleted_files: Vec<String>,
    pub failed_files: Vec<String>,
    pub retention_days: i64,
    pub scanned_files: i64,
    pub status: LogRetentionCleanupStatus,
}

/// `LogRetentionTimer`: dropping it cancels a cleanup that has not run; `detach()` keeps it.
pub type LogRetentionTimer = Scheduled;

/// `LogRetentionScheduleOptions`.
#[derive(Clone)]
pub struct LogRetentionScheduleOptions {
    pub log_dir: String,
    pub logger: Option<Arc<dyn Logger>>,
    pub retention_days: Option<f64>,
    pub delay_ms: Option<u64>,
    /// `now`: the time the cleanup compares against; `None` is the clock's wall time.
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    /// `setTimeout`: the clock that runs the timer.
    pub clock: Arc<dyn Clock>,
    pub tz: Option<Tz>,
}

/// `cleanupLogRetention`.
pub fn cleanup_log_retention(options: &LogRetentionCleanupOptions) -> LogRetentionCleanupResult {
    let tz = options.tz.clone().unwrap_or_else(Tz::local);
    let retention_days = normalize_retention_days(options.retention_days);
    let now = options
        .now
        .unwrap_or_else(|| zc_rt::SystemClock::new().wall_ms());
    let cutoff_date = get_cutoff_date(now, retention_days, &tz);
    let mut result = LogRetentionCleanupResult {
        cutoff_date: cutoff_date.clone(),
        deleted_files: Vec::new(),
        failed_files: Vec::new(),
        retention_days,
        scanned_files: 0,
        status: LogRetentionCleanupStatus::Completed,
    };

    let entries = match std::fs::read_dir(&options.log_dir)
        .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
    {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() == std::io::ErrorKind::NotFound {
                return result;
            }
            result.status = LogRetentionCleanupStatus::Failed;
            warn_cleanup_failed(options, &result, &error);
            return result;
        }
    };

    // node's readdir gives the names sorted by their bytes.
    let mut entries = entries;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(log_date) = parse_log_file_date(&name) else {
            continue;
        };

        result.scanned_files += 1;
        if log_date >= cutoff_date {
            continue;
        }

        match std::fs::remove_file(Path::new(&options.log_dir).join(&name)) {
            Ok(()) => result.deleted_files.push(name),
            Err(error) => {
                if error.kind() == std::io::ErrorKind::NotFound {
                    continue;
                }
                result.failed_files.push(name.clone());
                result.status = LogRetentionCleanupStatus::Failed;
                warn_delete_failed(options, &result, &name, &error);
            }
        }
    }

    if let Some(logger) = &options.logger {
        let mut extra = Map::new();
        extra.insert("cutoffDate".into(), Value::String(cutoff_date));
        extra.insert(
            "deletedFileCount".into(),
            Value::from(result.deleted_files.len()),
        );
        extra.insert(
            "failedFileCount".into(),
            Value::from(result.failed_files.len()),
        );
        extra.insert("logDir".into(), Value::String(options.log_dir.clone()));
        extra.insert("retentionDays".into(), Value::from(retention_days));
        extra.insert("scannedFiles".into(), Value::from(result.scanned_files));
        logger.debug(
            "Log retention cleanup completed",
            Some(&LogContext {
                event: Some("log.retention.cleanup.completed".into()),
                module: Some("adapters.logging".into()),
                status: Some(match result.status {
                    LogRetentionCleanupStatus::Completed => LogStatus::Completed,
                    LogRetentionCleanupStatus::Failed => LogStatus::Failed,
                }),
                extra,
                ..LogContext::default()
            }),
        );
    }
    result
}

/// `scheduleLogRetentionCleanup`: logs the plan, then runs [`cleanup_log_retention`] after
/// `delay_ms` (60 s).
pub fn schedule_log_retention_cleanup(options: LogRetentionScheduleOptions) -> LogRetentionTimer {
    let delay_ms = options.delay_ms.unwrap_or(LOG_CLEANUP_STARTUP_DELAY_MS);
    let retention_days = normalize_retention_days(options.retention_days);
    if let Some(logger) = &options.logger {
        let mut extra = Map::new();
        extra.insert("delayMs".into(), Value::from(delay_ms));
        extra.insert("logDir".into(), Value::String(options.log_dir.clone()));
        extra.insert("retentionDays".into(), Value::from(retention_days));
        logger.info(
            "Log retention cleanup scheduled",
            Some(&LogContext {
                event: Some("log.retention.cleanup.scheduled".into()),
                module: Some("adapters.logging".into()),
                status: Some(LogStatus::Waiting),
                extra,
                ..LogContext::default()
            }),
        );
    }
    let clock = options.clock.clone();
    clock.schedule(
        Duration::from_millis(delay_ms),
        Box::new(move || {
            let now = options
                .now
                .as_ref()
                .map_or_else(|| options.clock.wall_ms(), |now| now());
            let cleanup = LogRetentionCleanupOptions {
                log_dir: options.log_dir.clone(),
                logger: options.logger.clone(),
                now: Some(now),
                retention_days: Some(retention_days as f64),
                tz: options.tz.clone(),
            };
            // A timer task must not block: the file system work runs on its own thread.
            let _ =
                zc_rt::registry::Registry::global().try_spawn("log-retention-cleanup", move || {
                    cleanup_log_retention(&cleanup);
                });
        }),
    )
}

/// `formatLocalLogDate`: `YYYY-MM-DD` of `utc_ms` in `tz`.
pub fn format_local_log_date(utc_ms: i64, tz: &Tz) -> String {
    let civil = tz.civil_at(utc_ms);
    format_civil(civil.year, civil.month, civil.day)
}

fn format_civil(year: i64, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// `getCutoffDate`: the local date `retention_days - 1` days before today.
fn get_cutoff_date(now: i64, retention_days: i64, tz: &Tz) -> String {
    let civil = tz.civil_at(now);
    let days =
        zc_libs::tz::days_from_civil(civil.year, civil.month, civil.day) - retention_days + 1;
    let (year, month, day) = zc_libs::tz::civil_from_days(days);
    format_civil(year, month, day)
}

/// `normalizeRetentionDays`: 7 for an absent or non-finite value, else at least 1, truncated.
fn normalize_retention_days(retention_days: Option<f64>) -> i64 {
    match retention_days {
        Some(days) if days.is_finite() => (days.trunc() as i64).max(MIN_RETENTION_DAYS),
        _ => LOG_RETENTION_DAYS,
    }
}

/// `parseLogFileDate`: the date of `zcode-YYYY-MM-DD.jsonl` when it is a real calendar date.
/// `new Date(year, ...)` maps the years 0 to 99 to 1900 to 1999, so those names never match.
fn parse_log_file_date(file_name: &str) -> Option<String> {
    let date = file_name.strip_prefix("zcode-")?.strip_suffix(".jsonl")?;
    let bytes = date.as_bytes();
    let digits = |range: std::ops::Range<usize>| {
        bytes[range.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| date[range].parse::<i64>().ok())
            .flatten()
    };
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    let valid = year >= 100
        && (1..=12).contains(&month)
        && day >= 1
        && day <= i64::from(zc_libs::tz::days_in_month(year, month as u32));
    valid.then(|| date.to_string())
}

fn warn_cleanup_failed(
    options: &LogRetentionCleanupOptions,
    result: &LogRetentionCleanupResult,
    error: &std::io::Error,
) {
    if let Some(logger) = &options.logger {
        let mut extra = Map::new();
        extra.insert(
            "cutoffDate".into(),
            Value::String(result.cutoff_date.clone()),
        );
        extra.insert("error".into(), summarize_error(error));
        extra.insert("logDir".into(), Value::String(options.log_dir.clone()));
        extra.insert("retentionDays".into(), Value::from(result.retention_days));
        logger.warn(
            "Log retention cleanup failed",
            Some(&LogContext {
                event: Some("log.retention.cleanup.failed".into()),
                module: Some("adapters.logging".into()),
                status: Some(LogStatus::Failed),
                extra,
                ..LogContext::default()
            }),
        );
    }
}

fn warn_delete_failed(
    options: &LogRetentionCleanupOptions,
    result: &LogRetentionCleanupResult,
    file_name: &str,
    error: &std::io::Error,
) {
    if let Some(logger) = &options.logger {
        let mut extra = Map::new();
        extra.insert(
            "cutoffDate".into(),
            Value::String(result.cutoff_date.clone()),
        );
        extra.insert("error".into(), summarize_error(error));
        extra.insert("fileName".into(), Value::String(file_name.to_string()));
        extra.insert("logDir".into(), Value::String(options.log_dir.clone()));
        extra.insert("retentionDays".into(), Value::from(result.retention_days));
        logger.warn(
            "Log retention file delete failed",
            Some(&LogContext {
                event: Some("log.retention.delete.failed".into()),
                module: Some("adapters.logging".into()),
                status: Some(LogStatus::Failed),
                extra,
                ..LogContext::default()
            }),
        );
    }
}

/// `summarizeError`: `{ code, message, name }` (an absent code is left out, as JSON drops
/// `undefined`).
fn summarize_error(error: &std::io::Error) -> Value {
    let mut summary = Map::new();
    if let Some(code) = zc_libs::fsx::io_error_code(error) {
        summary.insert("code".into(), Value::String(code.to_string()));
    }
    summary.insert("message".into(), Value::String(error.to_string()));
    summary.insert("name".into(), Value::String("Error".to_string()));
    Value::Object(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use zc_contracts::logging::logger::LogLevel;

    const PROBE: &str = include_str!("../../../../lanes/t20/retention_probe.out");

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("log-retention-{}-{name}", std::process::id()))
    }

    /// The row of site `retention` of lanes/t23/listing_order_probe.out: the files are deleted in
    /// the order of node's sorted listing. The probe's day is 2026-01-31.
    #[test]
    fn the_order_of_a_listing_equals_the_original() {
        let row = include_str!("../../../../lanes/t23/listing_order_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .find(|row| row["site"] == "retention")
            .expect("the row");
        let dir = scratch("order");
        for file in row["files"].as_array().expect("files") {
            let path = dir.join(file[0].as_str().expect("a path"));
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
            std::fs::write(path, "").expect("write");
        }
        let result = cleanup_log_retention(&LogRetentionCleanupOptions {
            log_dir: dir.join("log").display().to_string(),
            logger: None,
            now: Some(1_769_860_800_000),
            retention_days: Some(3.0),
            tz: Some(Tz::utc()),
        });
        let answer = serde_json::json!({
            "deletedFiles": result.deleted_files, "scannedFiles": result.scanned_files,
        });
        assert_eq!(answer, row["out"]);
        std::fs::remove_dir_all(&dir).expect("the scratch directory is removed");
    }

    /// Records every call as `level message context-json`.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<String>>);

    impl Recorder {
        fn push(&self, level: LogLevel, message: &str, context: Option<&LogContext>) {
            let context = context.map_or("undefined".to_string(), |c| {
                zc_json::stringify::to_string(&serde_json::to_value(c).unwrap())
            });
            self.0
                .lock()
                .unwrap()
                .push(format!("{} {message} {context}", level.name()));
        }
    }

    impl Logger for Recorder {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.push(LogLevel::Debug, message, context);
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.push(LogLevel::Info, message, context);
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.push(LogLevel::Warn, message, context);
        }
        fn error(
            &self,
            message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            self.push(LogLevel::Error, message, context);
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Recorder::default())
        }
    }

    const NAMES: [&str; 12] = [
        "zcode-2026-03-01.jsonl",
        "zcode-2026-03-02.jsonl",
        "zcode-2026-03-08.jsonl",
        "zcode-2026-03-09.jsonl",
        "zcode-2026-03-10.jsonl",
        "zcode-2026-02-30.jsonl",
        "zcode-0050-01-01.jsonl",
        "zcode-2026-3-01.jsonl",
        "zcode-2025-12-31.jsonl",
        "other.jsonl",
        "zcode-2026-03-01.jsonl.bak",
        "zcode-2024-02-29.jsonl",
    ];

    /// The probe's rows: one cleanup per case, every file name rebuilt first.
    #[test]
    fn cleanups_equal_the_original() {
        let tz = Tz::named("Europe/Berlin").expect("the zone exists");
        let cases: [(&str, i64, Option<f64>); 5] = [
            (
                "default 7 days",
                zc_json::date::parse_iso("2026-03-10T12:00:00Z").unwrap(),
                None,
            ),
            (
                "1 day",
                zc_json::date::parse_iso("2026-03-10T12:00:00Z").unwrap(),
                Some(1.0),
            ),
            (
                "0.5 days",
                zc_json::date::parse_iso("2026-03-10T12:00:00Z").unwrap(),
                Some(0.5),
            ),
            (
                // Already the next day in the fixture zone.
                "3.9 days, local date",
                zc_json::date::parse_iso("2026-03-10T23:30:00Z").unwrap(),
                Some(3.9),
            ),
            (
                "NaN days",
                zc_json::date::parse_iso("2026-03-10T12:00:00Z").unwrap(),
                Some(f64::NAN),
            ),
        ];
        let mut lines = Vec::new();
        for (index, (name, now, days)) in cases.iter().enumerate() {
            let dir = scratch(&index.to_string());
            std::fs::create_dir_all(dir.join("zcode-2000-01-01.jsonl")).expect("a directory");
            for file in NAMES {
                std::fs::write(dir.join(file), "x").expect("write");
            }
            let recorder = Arc::new(Recorder::default());
            let mut result = cleanup_log_retention(&LogRetentionCleanupOptions {
                log_dir: dir.display().to_string(),
                logger: Some(recorder.clone()),
                now: Some(*now),
                retention_days: *days,
                tz: Some(tz.clone()),
            });
            result.deleted_files.sort();
            let logs = recorder.0.lock().unwrap().join(" | ");
            let logs = logs.replace(&dir.display().to_string(), "<dir>");
            lines.push(format!(
                "{name}\t{}\t{logs}",
                zc_json::stringify::to_string(&serde_json::to_value(&result).unwrap())
            ));
        }
        let missing = scratch("missing");
        let result = cleanup_log_retention(&LogRetentionCleanupOptions {
            log_dir: missing.display().to_string(),
            now: Some(0),
            tz: Some(tz),
            ..LogRetentionCleanupOptions::default()
        });
        lines.push(format!(
            "missing directory\t{}\t-",
            zc_json::stringify::to_string(&serde_json::to_value(&result).unwrap())
        ));
        let rows: Vec<&str> = PROBE.lines().collect();
        assert_eq!(lines, rows);
    }

    #[test]
    fn scheduling_logs_and_runs_on_the_clock() {
        let clock = Arc::new(zc_rt::FakeClock::new(0));
        let recorder = Arc::new(Recorder::default());
        let dir = scratch("scheduled");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("zcode-2020-01-01.jsonl"), "x").expect("write");
        let timer = schedule_log_retention_cleanup(LogRetentionScheduleOptions {
            log_dir: dir.display().to_string(),
            logger: Some(recorder.clone()),
            retention_days: Some(2.0),
            delay_ms: None,
            now: Some(Arc::new(|| 1_700_000_000_000)),
            clock: clock.clone(),
            tz: Some(Tz::utc()),
        });
        let first = recorder.0.lock().unwrap()[0].replace(&dir.display().to_string(), "<dir>");
        assert_eq!(
            first,
            "INFO Log retention cleanup scheduled {\"event\":\"log.retention.cleanup.scheduled\",\
             \"module\":\"adapters.logging\",\"status\":\"waiting\",\"delayMs\":60000,\
             \"logDir\":\"<dir>\",\"retentionDays\":2}"
        );
        clock.advance(Duration::from_millis(60_000));
        for _ in 0..200 {
            if !dir.join("zcode-2020-01-01.jsonl").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!dir.join("zcode-2020-01-01.jsonl").exists());
        drop(timer);
    }
}
