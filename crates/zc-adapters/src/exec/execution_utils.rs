//! Port of `apps/zcode-cli/packages/adapters/src/exec/execution-utils.ts`: the limits and small
//! helpers of the execution adapter.
//!
//! Differences from the TypeScript: `abortSignalReason` and `waitForPromise` have no Rust form
//! (cancellation reasons are `zc_rt::CancelReason`, waits take a timeout directly);
//! `isExpectedChildStdinClosureError` reads an `io::Error`; the output root reads the given
//! environment for `ZCODE_STORAGE_DIR` and the process's home directory, as `os.homedir()` does.
//! [`node_tmpdir`] is added: `os.tmpdir()` over a given environment.

use std::io;
use std::path::Path;

use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionRequest, ExecutionShellProfile,
};
use zc_shared::runtime_env::EnvRecord;

/// The time limit of a request that names none (five minutes).
pub const DEFAULT_TIMEOUT_MS: i64 = 300_000;
const MS_PER_SECOND: f64 = 1_000.0;
const MS_PER_MINUTE: f64 = 60.0 * MS_PER_SECOND;
const MS_PER_HOUR: f64 = 60.0 * MS_PER_MINUTE;
/// The inline output limit of a request that names none (10 MiB).
pub const DEFAULT_INLINE_OUTPUT_BYTES: i64 = 10 * 1024 * 1024;
/// The artifact limit of a non-Bash request that names none (50 MiB).
pub const DEFAULT_MAX_PERSISTED_OUTPUT_BYTES: i64 = 50 * 1024 * 1024;
/// The size at which a Bash output file stops the command (5 GiB).
pub const BASH_RUNTIME_OUTPUT_LIMIT_BYTES: i64 = 5 * 1024 * 1024 * 1024;
/// How long the pipes of an exited child may stay open (1 s).
pub const IO_DRAIN_TIMEOUT_MS: u64 = 1_000;
/// How long after `SIGKILL` an exit is waited for (5 s).
pub const FORCE_EXIT_AFTER_KILL_MS: u64 = 5_000;
/// When progress events start (2 s after the start).
pub const DEFAULT_PROGRESS_THRESHOLD_MS: u64 = 2_000;
/// How often progress events come (every second).
pub const DEFAULT_PROGRESS_INTERVAL_MS: u64 = 1_000;
/// How much output a progress event carries (4 KiB).
pub const DEFAULT_PROGRESS_TAIL_BYTES: u64 = 4 * 1024;

/// `<storage root>/cli/exec`: the storage root is `ZCODE_STORAGE_DIR` (trimmed) or
/// `~/.polybius`.
pub fn resolve_default_output_root_dir(process_env: &EnvRecord) -> String {
    let storage_root = process_env
        .get("ZCODE_STORAGE_DIR")
        .map(|value| value.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let home = zc_libs::fsx::home_dir().unwrap_or_default();
            home.join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
                .to_string_lossy()
                .into_owned()
        });
    Path::new(&storage_root)
        .join("cli")
        .join("exec")
        .to_string_lossy()
        .into_owned()
}

/// `os.tmpdir()` over `env`: `TMPDIR`, `TMP` or `TEMP`, else `/tmp`, without a trailing slash.
pub fn node_tmpdir(env: &EnvRecord) -> String {
    zc_libs::node_os::tmpdir(env)
}

/// The Node error code (`ENOENT`, `EACCES`, ...) of an I/O error, as Node puts it into
/// `error.code` and messages; `unknown` for an error without a known number.
pub fn node_error_code(error: &io::Error) -> String {
    let Some(errno) = error.raw_os_error() else {
        return match error.kind() {
            io::ErrorKind::NotFound => "ENOENT",
            io::ErrorKind::PermissionDenied => "EACCES",
            io::ErrorKind::AlreadyExists => "EEXIST",
            io::ErrorKind::BrokenPipe => "EPIPE",
            _ => "unknown",
        }
        .to_string();
    };
    let names: [(i32, &str); 22] = [
        (libc::EPERM, "EPERM"),
        (libc::ENOENT, "ENOENT"),
        (libc::E2BIG, "E2BIG"),
        (libc::ENOEXEC, "ENOEXEC"),
        (libc::EAGAIN, "EAGAIN"),
        (libc::ENOMEM, "ENOMEM"),
        (libc::EACCES, "EACCES"),
        (libc::EBUSY, "EBUSY"),
        (libc::EEXIST, "EEXIST"),
        (libc::ENOTDIR, "ENOTDIR"),
        (libc::EISDIR, "EISDIR"),
        (libc::EINVAL, "EINVAL"),
        (libc::EMFILE, "EMFILE"),
        (libc::ETXTBSY, "ETXTBSY"),
        (libc::ENOSPC, "ENOSPC"),
        (libc::EROFS, "EROFS"),
        (libc::EPIPE, "EPIPE"),
        (libc::ENAMETOOLONG, "ENAMETOOLONG"),
        (libc::ELOOP, "ELOOP"),
        (libc::EDQUOT, "EDQUOT"),
        (libc::ENFILE, "ENFILE"),
        (libc::EXDEV, "EXDEV"),
    ];
    names
        .iter()
        .find(|(number, _)| *number == errno)
        .map_or_else(|| format!("errno {errno}"), |(_, name)| name.to_string())
}

/// The error of writing to a child's standard input after it closed it (`EPIPE`).
pub fn is_expected_child_stdin_closure_error(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::BrokenPipe
}

/// The request runs a Bash-profile shell command, whose stdout and stderr go to one file.
pub fn is_bash_merged_output_request(request: &ExecutionRequest) -> bool {
    matches!(
        &request.command,
        ExecutionCommand::Shell {
            shell_profile: Some(ExecutionShellProfile::PosixBash),
            ..
        }
    )
}

/// Replaces what is not `[a-zA-Z0-9._-]` (per UTF-16 unit) with `_`, keeps the first 120 units,
/// and gives `unknown` for an empty result.
pub fn sanitize_path_segment(value: &str) -> String {
    let sanitized: String = zc_json::utf16::code_units(value)
        .take(120)
        .map(|unit| match char::from_u32(u32::from(unit)) {
            Some(c) if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') => c,
            _ => '_',
        })
        .collect();
    if sanitized.is_empty() {
        "unknown".to_string()
    } else {
        sanitized
    }
}

/// A time limit as people read it: `850ms`, `1.5s`, `2m`, `1.5h`.
pub fn format_timeout_duration(timeout_ms: f64) -> String {
    if !timeout_ms.is_finite() || timeout_ms < MS_PER_SECOND {
        if timeout_ms.is_nan() {
            return "NaNms".to_string();
        }
        if timeout_ms == f64::INFINITY {
            return "Infinityms".to_string();
        }
        let rounded = js_round(timeout_ms).max(0.0);
        return format!("{}ms", zc_json::number::to_js_string(rounded));
    }
    if timeout_ms < MS_PER_MINUTE {
        return format!("{}s", format_unit_value(timeout_ms / MS_PER_SECOND));
    }
    if timeout_ms < MS_PER_HOUR {
        return format!("{}m", format_unit_value(timeout_ms / MS_PER_MINUTE));
    }
    format!("{}h", format_unit_value(timeout_ms / MS_PER_HOUR))
}

fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

fn format_unit_value(value: f64) -> String {
    if value.fract() == 0.0 {
        return zc_json::number::to_js_string(value);
    }
    let fixed = zc_json::number::to_fixed(value, 1);
    fixed
        .strip_suffix(".0")
        .map_or(fixed.clone(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts.

    #[test]
    fn timeouts_print_as_the_original_prints_them() {
        let cases = [
            (0.0, "0ms"),
            (5.0, "5ms"),
            (999.4, "999ms"),
            (999.6, "1000ms"),
            (1000.0, "1s"),
            (1500.0, "1.5s"),
            (1050.0, "1.1s"),
            (59999.0, "60s"),
            (60000.0, "1m"),
            (90000.0, "1.5m"),
            (3599999.0, "60m"),
            (3600000.0, "1h"),
            (5400000.0, "1.5h"),
            (7200000.0, "2h"),
            (f64::NAN, "NaNms"),
            (-5.0, "0ms"),
            (f64::INFINITY, "Infinityms"),
        ];
        for (value, expected) in cases {
            assert_eq!(format_timeout_duration(value), expected, "{value}");
        }
    }

    #[test]
    fn path_segments_equal_the_original() {
        let cases = [
            ("sess_abc-1.2".to_string(), "sess_abc-1.2".to_string()),
            ("a/b c".to_string(), "a_b_c".to_string()),
            (String::new(), "unknown".to_string()),
            ("\u{e9}t\u{e9}".to_string(), "_t_".to_string()),
            ("x".repeat(130), "x".repeat(120)),
            ("call_01:x".to_string(), "call_01_x".to_string()),
            ("\u{1f600}".to_string(), "__".to_string()),
        ];
        for (value, expected) in cases {
            assert_eq!(sanitize_path_segment(&value), expected, "{value}");
        }
    }

    #[test]
    fn roots_and_temporary_directories() {
        let mut env = EnvRecord::new();
        env.insert("ZCODE_STORAGE_DIR".to_string(), "  /s  ".to_string());
        assert_eq!(resolve_default_output_root_dir(&env), "/s/cli/exec");
        assert_eq!(node_tmpdir(&EnvRecord::new()), "/tmp");
        env.insert("TMPDIR".to_string(), "/n/t/".to_string());
        assert_eq!(node_tmpdir(&env), "/n/t");
    }

    /// Every row of node 26.15.0; 24.14.0, which the original pins, is not measured.
    #[test]
    fn the_temporary_directory_is_nodes() {
        let record = include_str!("../../../../lanes/t23/os_tmpdir_probe.out");
        let mut wrong = Vec::new();
        let mut played = 0;
        for line in record.lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row is JSON");
            if row["type"] == "meta" {
                continue;
            }
            let env = serde_json::from_value(row["env"].clone()).expect("the row's variables");
            played += 1;
            let ours = node_tmpdir(&env);
            if row["answer"] != ours.as_str() {
                wrong.push(format!("{env:?}: {ours:?}"));
            }
        }
        assert_eq!(played, 63);
        let first = wrong.first();
        assert!(wrong.is_empty(), "{} wrong: {first:?}", wrong.len());
    }
}
