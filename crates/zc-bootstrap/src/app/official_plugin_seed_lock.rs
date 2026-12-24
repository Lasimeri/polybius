//! Port of `apps/zcode-cli/packages/bootstrap/src/app/official-plugin-seed-lock.ts` (143 lines):
//! one writer at a time for the cache of a bundled plugin, across processes. The lock is a
//! directory beside the cache (`<cache>.seed-lock`) with the owner's process id in `owner.json`.
//!
//! DIFFERENCES OF FORM
//! - The clock is a parameter; the original takes `Date.now()` and blocks its thread.
//! - A process is alive when `/proc/<pid>` exists (the original sends signal 0 and counts `EPERM`
//!   as alive: the same answer).

use std::time::UNIX_EPOCH;

use serde_json::{Value, json};
use zc_adapters::config::file_config_adapter::js_json_parse;
use zc_adapters::plugins::helpers::{make_directories, path_exists};
use zc_adapters::plugins::source_errors::PluginError;
use zc_adapters::skills::roots::{dirname, join};
use zc_rt::Clock;

use super::official_plugin_cache_fs::{
    OfficialPluginError, remove_tree, rename, sleep, write_file,
};

const DEFAULT_RETRY_DELAY_MS: i64 = 50;
const DEFAULT_STALE_LOCK_AGE_MS: i64 = 60_000;
const DEFAULT_TIMEOUT_MS: i64 = 15_000;
const SEED_LOCK_TIMEOUT_ERROR_CODE: &str = "ZCODE_PLUGIN_SEED_LOCK_TIMEOUT";
const LOCK_RACE_CODES: [&str; 6] = ["EACCES", "EBUSY", "EEXIST", "ENOENT", "ENOTEMPTY", "EPERM"];
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// The times of a lock; the defaults are 50 ms, 60 s and 15 s.
#[derive(Debug, Clone, Copy, Default)]
pub struct OfficialPluginSeedLockOptions {
    /// The wait between two attempts.
    pub retry_delay_ms: Option<i64>,
    /// From this age on a lock without a readable owner is left over.
    pub stale_lock_age_ms: Option<i64>,
    /// The longest wait for the lock.
    pub timeout_ms: Option<i64>,
}

/// Runs `action` while this process holds the lock of `target_root`.
pub fn with_official_plugin_seed_lock<T>(
    target_root: &str,
    action: impl FnOnce() -> Result<T, OfficialPluginError>,
    options: OfficialPluginSeedLockOptions,
    clock: &dyn Clock,
) -> Result<T, OfficialPluginError> {
    let retry_delay_ms = options.retry_delay_ms.unwrap_or(DEFAULT_RETRY_DELAY_MS);
    let stale_lock_age_ms = options
        .stale_lock_age_ms
        .unwrap_or(DEFAULT_STALE_LOCK_AGE_MS);
    let timeout_ms = options.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
    let lock_root = format!("{target_root}.seed-lock");
    let started_at = clock.wall_ms();

    make_directories(&dirname(&lock_root))?;
    while let Err(error) = std::fs::create_dir(&lock_root) {
        let error = PluginError::system(&error, "mkdir", &lock_root);
        if error.code() != Some("EEXIST") {
            return Err(error.into());
        }
        try_take_over_stale_lock(&lock_root, stale_lock_age_ms, clock)?;
        // As in the original: a lock that was just taken over does not save an attempt whose
        // time is over.
        if clock.wall_ms() - started_at >= timeout_ms {
            return Err(OfficialPluginError::new(format!(
                "[official-plugin-seed-lock] timed out waiting for {lock_root}"
            ))
            .with_code(SEED_LOCK_TIMEOUT_ERROR_CODE));
        }
        sleep(clock, retry_delay_ms);
    }

    let owner = json!({
        "createdAt": zc_json::date::to_iso(clock.wall_ms()),
        "pid": std::process::id(),
    });
    let owner = zc_json::stringify::to_string(&owner);
    let result =
        write_file(&join(&lock_root, "owner.json"), owner.as_bytes()).and_then(|()| action());
    remove_lock_directory(&lock_root, clock)?;
    result
}

/// Whether the lock could not be had in time: the callers go on with the cache as it is.
pub fn is_official_plugin_seed_lock_timeout_error(error: &OfficialPluginError) -> bool {
    error.is(SEED_LOCK_TIMEOUT_ERROR_CODE)
}

/// Removes the lock when its process is gone, or when it names none and is old.
fn try_take_over_stale_lock(
    lock_root: &str,
    stale_lock_age_ms: i64,
    clock: &dyn Clock,
) -> Result<(), OfficialPluginError> {
    let modified = match std::fs::metadata(lock_root).and_then(|info| info.modified()) {
        Ok(modified) => modified,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(PluginError::system(&error, "stat", lock_root).into()),
    };
    let modified_ms = modified
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as i64);
    let age_ms = clock.wall_ms() - modified_ms;

    match read_lock_owner_pid(lock_root)? {
        Some(pid) if path_exists(&format!("/proc/{pid}")) => return Ok(()),
        None if age_ms < stale_lock_age_ms => return Ok(()),
        _ => {}
    }

    // Removing the lock where it stands could hit a new one another process has just made. The
    // rename says whose the old one is; only a directory renamed here is removed.
    let stale_root = format!(
        "{lock_root}.stale-{}-{}",
        std::process::id(),
        clock.wall_ms()
    );
    match rename(lock_root, &stale_root) {
        Ok(()) => remove_lock_directory(&stale_root, clock),
        Err(error) if LOCK_RACE_CODES.iter().any(|code| error.is(code)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// The owner's process id; `None` when the file is missing, is no JSON or names no process.
fn read_lock_owner_pid(lock_root: &str) -> Result<Option<i64>, OfficialPluginError> {
    let path = join(lock_root, "owner.json");
    let text = match std::fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(PluginError::system(&error, "open", &path).into()),
    };
    let Ok(owner) = js_json_parse(&text) else {
        return Ok(None);
    };
    if owner == Value::Null {
        // The message of the TypeError the original ends with here, in node's wording (recorded
        // under v26.15.0; 24.14.0 is not measured).
        return Err(OfficialPluginError::new(
            "Cannot read properties of null (reading 'pid')",
        ));
    }
    let pid = owner.get("pid").and_then(Value::as_f64);
    let pid = pid.filter(|pid| pid.fract() == 0.0 && *pid > 0.0 && *pid <= MAX_SAFE_INTEGER);
    Ok(pid.map(|pid| pid as i64))
}

fn remove_lock_directory(path: &str, clock: &dyn Clock) -> Result<(), OfficialPluginError> {
    remove_tree(path, 5, DEFAULT_RETRY_DELAY_MS, clock)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use zc_rt::SystemClock;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::{failure, names, rows, scratch};

    /// The rows `lock` of plugin_seed_leaves_probe.out.
    #[test]
    fn the_lock_is_taken_left_and_taken_over_as_in_the_original() {
        let scratch = scratch("lock");
        let clock = SystemClock::new();
        for row in rows("lock", 20) {
            let name = row["case"].as_str().expect("a name");
            let root = scratch.join(name);
            let directory = root.join("cache/one");
            let target = directory.join("1.0.0").display().to_string();
            let lock = directory.join("1.0.0.seed-lock");
            std::fs::create_dir_all(&root).expect("a directory");
            if row.get("parent").is_some() {
                std::fs::write(root.join("cache"), "a file").expect("a file");
            } else if row.get("file").is_some() {
                std::fs::create_dir_all(&directory).expect("a directory");
                std::fs::write(&lock, "a file").expect("a file");
            } else if row.get("lock").is_some() {
                std::fs::create_dir_all(&lock).expect("a directory");
            }
            if let Some(owner) = row.get("owner").and_then(Value::as_str) {
                let owner = owner
                    .replace("OWNPID", &std::process::id().to_string())
                    .replace("DEADPID", "2147483646");
                std::fs::write(lock.join("owner.json"), owner).expect("a file");
            }
            if let Some(age) = row.get("age").and_then(Value::as_u64) {
                let time = SystemTime::now() - Duration::from_secs(age);
                let file = std::fs::File::open(&lock).expect("the lock");
                file.set_modified(time).expect("a time");
            }
            let mut during = Value::Null;
            let result = with_official_plugin_seed_lock(
                &target,
                || {
                    let text = std::fs::read_to_string(lock.join("owner.json")).expect("the owner");
                    let owner: Value = serde_json::from_str(&text).expect("a JSON text");
                    let keys: Vec<&String> = owner.as_object().expect("an object").keys().collect();
                    let created = owner["createdAt"].as_str().expect("a time");
                    let parsed = zc_json::date::parse_iso(created).expect("an ISO time");
                    during = json!({
                        "names": names(&lock.display().to_string()),
                        "keys": keys,
                        "own": owner["pid"] == std::process::id(),
                        "iso": zc_json::date::to_iso(parsed) == created,
                    });
                    match row.get("fails") {
                        Some(_) => Err(OfficialPluginError::new("the action failed")),
                        None => Ok("done"),
                    }
                },
                OfficialPluginSeedLockOptions {
                    retry_delay_ms: Some(5),
                    stale_lock_age_ms: None,
                    timeout_ms: row["timeoutMs"].as_i64(),
                },
                &clock,
            );
            match result {
                Ok(value) => assert_eq!(json!(value), row["value"], "{name}"),
                Err(mut error) => {
                    let place = root.display().to_string();
                    error.message = error.message.replace(&place, "SCRATCH");
                    assert_eq!(failure(&error), row["error"], "{name}");
                    let timed_out = is_official_plugin_seed_lock_timeout_error(&error);
                    assert_eq!(json!(timed_out), row["timedOut"], "{name}");
                }
            }
            assert_eq!(during, row["during"], "{name}");
            let left = names(&directory.display().to_string());
            assert_eq!(left, row["left"], "{name}");
        }
    }
}
