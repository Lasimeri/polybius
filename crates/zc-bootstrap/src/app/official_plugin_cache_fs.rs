//! Port of `apps/zcode-cli/packages/bootstrap/src/app/official-plugin-cache-fs.ts` (135 lines):
//! the file operations on the cache of the bundled plugins, repeated for a short time when the
//! system refuses them for a passing reason (another process holds a file).
//!
//! DIFFERENCES OF FORM
//! - `now` and `sleep` of a budget are a [`Clock`].
//! - The number of attempts stands in the error, [`OfficialPluginError::attempts`]; the original
//!   writes it as a hidden member of whatever was thrown.
//!
//! READ, NOT PROBED: the repetitions inside node's `rmSync` (`maxRetries`, `retryDelay`).

use std::fmt;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;
use std::time::Duration;

use zc_adapters::plugins::helpers::remove_path;
use zc_adapters::plugins::source_errors::PluginError;
use zc_adapters::skills::roots::{dirname, join};
use zc_rt::{CancelToken, Clock, SystemClock};

const DEFAULT_RETRY_DURATION_MS: i64 = 1_500;
const RETRY_DELAYS_MS: [i64; 3] = [25, 50, 100];
const TRANSIENT_ERROR_CODES: [&str; 5] = ["EACCES", "EBUSY", "EEXIST", "ENOTEMPTY", "EPERM"];
/// The codes for which node's `rmSync` tries again by itself.
const REMOVE_RETRY_CODES: [&str; 5] = ["EBUSY", "EMFILE", "ENFILE", "ENOTEMPTY", "EPERM"];

/// An error of the bundled plugins: `error.message` and `error.code`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialPluginError {
    /// `error.message`.
    pub message: String,
    /// `error.code`: of the system, or one of this program's own.
    pub code: Option<String>,
    /// How often the operation was tried; 1 when nobody counted.
    pub attempts: u32,
}

impl OfficialPluginError {
    /// `new Error(message)`.
    pub fn new(message: impl Into<String>) -> OfficialPluginError {
        OfficialPluginError {
            message: message.into(),
            code: None,
            attempts: 1,
        }
    }

    /// The same error with a code.
    pub fn with_code(mut self, code: &str) -> OfficialPluginError {
        self.code = Some(code.to_string());
        self
    }

    /// Whether the error has this code.
    pub fn is(&self, code: &str) -> bool {
        self.code.as_deref() == Some(code)
    }
}

impl From<PluginError> for OfficialPluginError {
    fn from(error: PluginError) -> OfficialPluginError {
        OfficialPluginError {
            code: error.code().map(str::to_string),
            message: error.message,
            attempts: 1,
        }
    }
}

impl fmt::Display for OfficialPluginError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for OfficialPluginError {}

/// How long operations may be repeated, together.
#[derive(Clone)]
pub struct OfficialPluginCacheRetryBudget {
    /// No wait goes beyond this time.
    pub deadline_at: i64,
    /// The clock of the deadline and of the waits.
    pub clock: Arc<dyn Clock>,
}

/// A budget from now on: 1.5 s without a duration, the system's clock without a clock.
pub fn create_official_plugin_cache_retry_budget(
    duration_ms: Option<i64>,
    clock: Option<Arc<dyn Clock>>,
) -> OfficialPluginCacheRetryBudget {
    let clock = clock.unwrap_or_else(|| Arc::new(SystemClock::new()));
    OfficialPluginCacheRetryBudget {
        deadline_at: clock.wall_ms() + duration_ms.unwrap_or(DEFAULT_RETRY_DURATION_MS),
        clock,
    }
}

/// Whether the system may allow the same operation a moment later.
pub fn is_transient_official_plugin_cache_fs_error(error: &OfficialPluginError) -> bool {
    let code = error.code.as_deref();
    code.is_some_and(|code| TRANSIENT_ERROR_CODES.contains(&code))
}

/// `getOfficialPluginCacheRetryAttempts(error)`.
pub fn get_official_plugin_cache_retry_attempts(error: &OfficialPluginError) -> u32 {
    error.attempts
}

/// Runs `operation` until it succeeds, fails for a lasting reason, was tried four times or the
/// next wait would go beyond the budget.
pub fn retry_official_plugin_cache_fs<T>(
    mut operation: impl FnMut() -> Result<T, OfficialPluginError>,
    budget: &OfficialPluginCacheRetryBudget,
) -> Result<T, OfficialPluginError> {
    let mut attempts: u32 = 0;
    loop {
        attempts += 1;
        let mut error = match operation() {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        error.attempts = attempts;
        let delay_ms = RETRY_DELAYS_MS.get(attempts as usize - 1).copied();
        match delay_ms {
            Some(delay_ms)
                if is_transient_official_plugin_cache_fs_error(&error)
                    && budget.clock.wall_ms() + delay_ms <= budget.deadline_at =>
            {
                sleep(budget.clock.as_ref(), delay_ms);
            }
            _ => return Err(error),
        }
    }
}

/// Removes a directory of the cache; one that is not there is no error.
pub fn remove_official_plugin_cache_directory(
    path: &str,
    budget: &OfficialPluginCacheRetryBudget,
) -> Result<(), OfficialPluginError> {
    retry_official_plugin_cache_fs(|| remove_tree(path, 3, 25, budget.clock.as_ref()), budget)
}

/// Renames a path of the cache.
pub fn rename_official_plugin_cache_path(
    from_path: &str,
    to_path: &str,
    budget: &OfficialPluginCacheRetryBudget,
) -> Result<(), OfficialPluginError> {
    retry_official_plugin_cache_fs(|| rename(from_path, to_path), budget)
}

/// Writes a file beside its place and renames it there: a reader sees the old text or the new.
pub fn write_text_file_atomically_with_retry(
    file_path: &str,
    contents: &str,
    budget: &OfficialPluginCacheRetryBudget,
) -> Result<(), OfficialPluginError> {
    let temporary_path = join(
        &dirname(file_path),
        &format!(
            ".tmp-{}-{}-{}",
            std::process::id(),
            budget.clock.wall_ms(),
            zc_libs::ids::random_hex(7)
        ),
    );
    let written =
        retry_official_plugin_cache_fs(|| write_file(&temporary_path, contents.as_bytes()), budget)
            .and_then(|()| rename_official_plugin_cache_path(&temporary_path, file_path, budget));
    if written.is_err() {
        // A file that stays behind must not hide the error of the writing. Its name is its own.
        let _ = remove_path(&temporary_path);
    }
    written
}

/// `writeFileSync(path, bytes)`.
pub(super) fn write_file(path: &str, bytes: &[u8]) -> Result<(), OfficialPluginError> {
    write_file_with_mode(path, bytes, 0o666)
}

/// `writeFileSync(path, bytes, { mode })`: the mode counts for a new file, less the process's mask.
pub(super) fn write_file_with_mode(
    path: &str,
    bytes: &[u8],
    mode: u32,
) -> Result<(), OfficialPluginError> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(mode);
    let written = options
        .open(path)
        .and_then(|mut file| file.write_all(bytes));
    written.map_err(|error| match error.kind() {
        // Opening a directory for writing fails at once, with the path; `PluginError::system` has
        // the text of reading one.
        ErrorKind::IsADirectory => OfficialPluginError::new(format!(
            "EISDIR: illegal operation on a directory, open '{path}'"
        ))
        .with_code("EISDIR"),
        _ => PluginError::system(&error, "open", path).into(),
    })
}

/// `renameSync(from, to)`.
pub(super) fn rename(from_path: &str, to_path: &str) -> Result<(), OfficialPluginError> {
    // node names both paths: `rename '<from>' -> '<to>'`.
    std::fs::rename(from_path, to_path).map_err(|error| {
        PluginError::system(&error, "rename", &format!("{from_path}' -> '{to_path}")).into()
    })
}

/// `rmSync(path, { force: true, recursive: true, maxRetries, retryDelay })`: each wait is longer
/// than the one before by `retry_delay_ms`.
pub(super) fn remove_tree(
    path: &str,
    max_retries: i64,
    retry_delay_ms: i64,
    clock: &dyn Clock,
) -> Result<(), OfficialPluginError> {
    let mut retries = 0;
    loop {
        let Err(error) = remove_path(path) else {
            return Ok(());
        };
        let passing = error
            .code()
            .is_some_and(|code| REMOVE_RETRY_CODES.contains(&code));
        if !passing || retries >= max_retries {
            return Err(error.into());
        }
        retries += 1;
        sleep(clock, retries * retry_delay_ms);
    }
}

/// A wait of this thread; none for a time that is not positive.
pub(super) fn sleep(clock: &dyn Clock, delay_ms: i64) {
    if let Ok(delay_ms) = u64::try_from(delay_ms)
        && delay_ms > 0
    {
        // Nothing cancels this token.
        let _ = clock.sleep(Duration::from_millis(delay_ms), &CancelToken::new());
    }
}

/// The record of the six files of the bundled plugins, for their tests.
#[cfg(test)]
pub(crate) mod probe {
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::OfficialPluginError;

    /// Puts `new` for `old` into every text of `value` and tells how many held it.
    fn replace_text(value: &mut Value, old: &str, new: &str) -> usize {
        match value {
            Value::String(text) if text.contains(old) => {
                *text = text.replace(old, new);
                1
            }
            Value::Array(items) => items.iter_mut().map(|it| replace_text(it, old, new)).sum(),
            Value::Object(map) => map.values_mut().map(|it| replace_text(it, old, new)).sum(),
            _ => 0,
        }
    }

    /// The record `name`, taken under bun, with node's messages in place of bun's (of `JSON.parse`
    /// and of a property read of null): the rows `record` of engine_errors_probe.out, recorded
    /// under node v26.15.0 (24.14.0, which the original's package names, is not measured).
    pub(crate) fn with_nodes_texts(name: &str, record: &str) -> String {
        let rows: Vec<Value> = include_str!("../../../../lanes/t23/engine_errors_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row["kind"] == "record" && row["record"] == name)
            .collect();
        assert!(!rows.is_empty(), "no row for {name}");
        let mut lines: Vec<String> = record.lines().map(str::to_string).collect();
        for row in rows {
            let line = row["line"].as_u64().expect("a line") as usize - 1;
            let text = |key: &str| row[key].as_str().expect("a text").to_string();
            let mut value = serde_json::from_str(&lines[line]).expect("a JSON row");
            let count = replace_text(&mut value, &text("bun"), &text("text"));
            assert!(count > 0, "line {} of {name}", line + 1);
            lines[line] = value.to_string();
        }
        lines.join("\n")
    }

    /// The rows of `kind`, each `count` of them.
    pub(crate) fn rows(kind: &str, count: usize) -> Vec<Value> {
        let record = include_str!("../../../../lanes/t23/plugin_seed_leaves_probe.out");
        let rows: Vec<Value> = with_nodes_texts("lanes/t23/plugin_seed_leaves_probe.out", record)
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    /// An empty directory beside the test executable.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let parent = exe.parent().expect("the executable stands in a directory");
        let dir = parent.join(format!("official-plugins-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("an old scratch directory can be removed");
        }
        std::fs::create_dir_all(&dir).expect("a scratch directory can be created");
        dir
    }

    /// `error` as the probe writes it.
    pub(crate) fn failure(error: &OfficialPluginError) -> Value {
        match &error.code {
            Some(code) => json!({ "message": error.message, "code": code }),
            None => json!({ "message": error.message }),
        }
    }

    /// The names of a directory, `null` when it is none.
    pub(crate) fn names(directory: &str) -> Value {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return Value::Null;
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("an entry").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        json!(names)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_rt::{RtResult, Scheduled};

    use super::probe::{failure, names, rows, scratch};
    use super::*;

    /// A clock that only its own waits move.
    struct OwnClock {
        now: Mutex<i64>,
        slept: Mutex<Vec<u64>>,
    }

    impl OwnClock {
        fn at(now: i64) -> Arc<OwnClock> {
            Arc::new(OwnClock {
                now: Mutex::new(now),
                slept: Mutex::new(Vec::new()),
            })
        }
    }

    impl Clock for OwnClock {
        fn now_ms(&self) -> u64 {
            self.wall_ms() as u64
        }

        fn wall_ms(&self) -> i64 {
            *self.now.lock().expect("the time")
        }

        fn sleep(&self, duration: Duration, _cancel: &CancelToken) -> RtResult<()> {
            let delay = duration.as_millis() as u64;
            self.slept.lock().expect("the waits").push(delay);
            *self.now.lock().expect("the time") += delay as i64;
            Ok(())
        }

        fn schedule(&self, _after: Duration, _task: Box<dyn FnOnce() + Send>) -> Scheduled {
            unreachable!("nothing is scheduled")
        }
    }

    #[test]
    fn an_operation_is_repeated_as_the_original_repeats_it() {
        for row in rows("retry", 13) {
            let clock = OwnClock::at(1000);
            let budget = create_official_plugin_cache_retry_budget(
                row["durationMs"].as_i64(),
                Some(clock.clone()),
            );
            assert_eq!(json!(budget.deadline_at), row["deadlineAt"], "{row}");
            let mut calls = 0;
            let result = retry_official_plugin_cache_fs(
                || {
                    calls += 1;
                    match row["failures"][calls - 1].as_str() {
                        None => Ok("done"),
                        Some("plain") => Err(OfficialPluginError::new("plain")),
                        Some(code) => {
                            Err(OfficialPluginError::new(format!("failed {code}")).with_code(code))
                        }
                    }
                },
                &budget,
            );
            match result {
                Ok(value) => assert_eq!(json!(value), row["value"], "{row}"),
                Err(error) => {
                    assert_eq!(failure(&error), row["error"], "{row}");
                    let attempts = get_official_plugin_cache_retry_attempts(&error);
                    assert_eq!(json!(attempts), row["attempts"], "{row}");
                    let transient = is_transient_official_plugin_cache_fs_error(&error);
                    assert_eq!(json!(transient), row["transient"], "{row}");
                }
            }
            assert_eq!(json!(calls), row["calls"], "{row}");
            let slept = clock.slept.lock().expect("the waits");
            assert_eq!(json!(*slept), row["slept"], "{row}");
        }
    }

    #[test]
    fn a_file_is_replaced_whole_or_not_at_all() {
        let scratch = scratch("write");
        for row in rows("write", 5) {
            let name = row["case"].as_str().expect("a name");
            let root = scratch.join(name);
            let directory = root.join("d");
            std::fs::create_dir_all(&root).expect("a directory");
            let make = |path: &std::path::Path| std::fs::create_dir_all(path).expect("a directory");
            match name {
                "write-new" => make(&directory),
                "write-over" => {
                    make(&directory);
                    std::fs::write(directory.join("f.json"), "old and longer").expect("a file");
                }
                "write-onto-directory" => {
                    make(&directory.join("f.json"));
                    std::fs::write(directory.join("f.json/x"), "x").expect("a file");
                }
                "write-below-file" => std::fs::write(&directory, "a file").expect("a file"),
                _ => {}
            }
            let clock = OwnClock::at(0);
            let budget = create_official_plugin_cache_retry_budget(None, Some(clock.clone()));
            let path = directory.join("f.json").display().to_string();
            let result = write_text_file_atomically_with_retry(&path, "new\n", &budget);
            if let Err(error) = &result {
                let place = root.display().to_string();
                let mut message = error.message.replace(&place, "SCRATCH");
                let start = message.find(".tmp-").expect("the temporary name");
                let end = start + message[start..].find('\'').expect("its end");
                message.replace_range(start..end, ".tmp-RANDOM");
                assert_eq!(json!(message), row["error"]["message"], "{name}");
                assert_eq!(json!(error.code), row["error"]["code"], "{name}");
                assert_eq!(json!(error.attempts), row["attempts"], "{name}");
            }
            assert_eq!(result.is_err(), row.get("error").is_some(), "{name}");
            assert_eq!(json!(clock.wall_ms()), row["waited"], "{name}");
            assert_eq!(
                names(&directory.display().to_string()),
                row["left"],
                "{name}"
            );
            let text = std::fs::read_to_string(&path).ok();
            assert_eq!(text.map_or(Value::Null, Value::from), row["text"], "{name}");
        }
    }

    #[test]
    fn a_directory_is_removed_and_a_missing_one_is_no_error() {
        let root = scratch("remove");
        std::fs::create_dir_all(root.join("a/b")).expect("a directory");
        std::fs::write(root.join("a/b/c"), "x").expect("a file");
        let budget = create_official_plugin_cache_retry_budget(None, None);
        let path = root.join("a").display().to_string();
        for _ in 0..2 {
            assert_eq!(
                remove_official_plugin_cache_directory(&path, &budget),
                Ok(())
            );
            assert!(!root.join("a").exists());
        }
    }
}
