//! Port of `apps/zcode-cli/packages/adapters/src/plugins/helpers.ts`: paths inside a plugin root,
//! small readers of unknown values, file checks and the cleanup of temporary sources.
//!
//! Differences: an `unknown` value is a `serde_json::Value`; `isRecord` is a match on its object
//! form. The second half of the file holds what the TypeScript takes from node and the language
//! (`path.relative`, `readFileSync`, `rm`, `String(value)`), for the files of this directory.

use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use zc_contracts::plugins::index::PluginOptionValue;
use zc_rt::{CancelToken, Clock, SystemClock};

use super::source_errors::PluginError;
use crate::skills::roots::resolve_path;

const PLUGIN_SOURCE_CLEANUP_RETRY_DELAYS_MS: [u64; 3] = [0, 25, 100];

/// `raw_path` below `root_path`, `None` when it is absolute or leaves the root.
pub fn resolve_inside(root_path: &str, raw_path: &str) -> Option<String> {
    if raw_path.starts_with('/') {
        return None;
    }
    let resolved = resolve_path(root_path, raw_path);
    let rel = relative(root_path, &resolved);
    (rel.is_empty() || (!rel.starts_with("..") && !rel.contains("../"))).then_some(resolved)
}

/// A plugin id as a directory name: every UTF-16 unit outside `[a-zA-Z0-9_.@-]` becomes `-`.
pub fn sanitize_plugin_id(plugin_id: &str) -> String {
    let mut result = String::with_capacity(plugin_id.len());
    for character in plugin_id.chars() {
        if character.is_ascii_alphanumeric() || "_.@-".contains(character) {
            result.push(character);
        } else {
            result.extend(std::iter::repeat_n('-', character.len_utf16()));
        }
    }
    result
}

/// A path or a list of paths; entries that are no text are dropped.
pub fn parse_path_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(path)) => vec![path.clone()],
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// The value as a plugin option: a text, a number or a boolean.
pub fn plugin_option_value(value: &Value) -> Option<PluginOptionValue> {
    match value {
        Value::String(text) => Some(PluginOptionValue::String(text.clone())),
        Value::Number(number) => Some(PluginOptionValue::Number(number.clone())),
        Value::Bool(flag) => Some(PluginOptionValue::Boolean(*flag)),
        _ => None,
    }
}

/// Whether `path` is a directory (links are followed).
pub fn directory_exists(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|info| info.is_dir())
}

/// Whether nothing is at `path`. Only `ENOENT` and `ENOTDIR` count: a permission error is not a
/// missing path, and no caller may report it as one.
pub fn is_missing_path(path: &str) -> bool {
    match fs::metadata(path) {
        Ok(_) => false,
        Err(error) => matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        ),
    }
}

/// Whether `path` is a file (links are followed).
pub fn file_exists(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|info| info.is_file())
}

/// Whether the error is `ENOENT`.
pub fn is_not_found_error(error: &PluginError) -> bool {
    error.code() == Some("ENOENT")
}

/// Runs `cleanup` up to three times (at once, after 25 ms, after 100 ms more); the last error.
pub fn cleanup_plugin_source_best_effort(
    cleanup: impl FnMut() -> Result<(), PluginError>,
) -> Option<PluginError> {
    cleanup_with_delays(cleanup, &PLUGIN_SOURCE_CLEANUP_RETRY_DELAYS_MS)
}

/// [`cleanup_plugin_source_best_effort`] with the delays before each try.
pub fn cleanup_with_delays(
    mut cleanup: impl FnMut() -> Result<(), PluginError>,
    retry_delays_ms: &[u64],
) -> Option<PluginError> {
    let mut cleanup_error = None;
    for delay_ms in retry_delays_ms {
        if *delay_ms > 0 {
            // A token nobody cancels: the original's timer has no signal either.
            let slept =
                SystemClock::new().sleep(Duration::from_millis(*delay_ms), &CancelToken::new());
            debug_assert!(slept.is_ok(), "an uncancelled sleep ends normally");
        }
        match cleanup() {
            Ok(()) => return None,
            Err(error) => cleanup_error = Some(error),
        }
    }
    cleanup_error
}

/// The primary error with the text of a failed cleanup behind it: a temporary directory that
/// stays is an additional note and never replaces the error of the download, check or extraction.
pub fn append_plugin_source_cleanup_error(
    mut primary_error: PluginError,
    cleanup_error: Option<&PluginError>,
) -> PluginError {
    if let Some(cleanup_error) = cleanup_error {
        primary_error.message = format!(
            "{}; plugin source cleanup also failed: {}",
            primary_error.message, cleanup_error.message
        );
    }
    primary_error
}

/// An error when the operation was cancelled.
pub fn throw_if_aborted(cancel: &CancelToken) -> Result<(), PluginError> {
    if cancel.is_cancelled() {
        return Err(PluginError::cancelled());
    }
    Ok(())
}

/// `path.relative(from, to)` for absolute POSIX paths.
pub(crate) fn relative(from: &str, to: &str) -> String {
    let from = resolve_path("/", from);
    let to = resolve_path("/", to);
    let parts = |path: &str| -> Vec<String> {
        path.split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (from, to) = (parts(&from), parts(&to));
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut result = vec!["..".to_string(); from.len() - shared];
    result.extend_from_slice(&to[shared..]);
    result.join("/")
}

/// `resolve(path)`: against the working directory of the process.
pub fn resolve_from_cwd(path: &str) -> String {
    let cwd = std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_string());
    resolve_path(&cwd, path)
}

/// `readFileSync(path, "utf8")`: bytes that are no UTF-8 become U+FFFD.
pub(crate) fn read_text(path: &str) -> Result<String, PluginError> {
    fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| PluginError::system(&error, "open", path))
}

/// `mkdir(path, { recursive: true })`.
pub fn make_directories(path: &str) -> Result<(), PluginError> {
    fs::create_dir_all(path).map_err(|error| PluginError::system(&error, "mkdir", path))
}

/// `rm(path, { force: true, recursive: true })`: a missing path is no error, a link is removed
/// and not followed.
pub fn remove_path(path: &str) -> Result<(), PluginError> {
    let removed = match fs::symlink_metadata(path) {
        Ok(info) if info.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(PluginError::system(&error, "rm", path))
        }
        _ => Ok(()),
    }
}

/// `existsSync(path)`.
pub fn path_exists(path: &str) -> bool {
    Path::new(path).exists()
}

/// The names in a directory with the type of each entry (links are not followed), sorted: node
/// lists a directory in the order of its bytes.
pub fn read_directory(path: &str) -> Result<Vec<(String, fs::FileType)>, PluginError> {
    let failed = |error: io::Error| PluginError::system(&error, "scandir", path);
    let mut entries = Vec::new();
    for entry in fs::read_dir(path).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push((name, entry.file_type().map_err(failed)?));
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(entries)
}

/// `String(value)`, with `undefined` for an absent value.
pub(crate) fn js_string_of(value: Option<&Value>) -> String {
    value.map_or_else(|| "undefined".to_string(), js_string)
}

/// `String(value)` of a JSON value.
pub(crate) fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
        Value::Bool(_) | Value::Number(_) => zc_json::stringify::to_string(value),
    }
}

/// The records of lane t23's plugin probes, for the tests of this directory.
#[cfg(test)]
pub(crate) mod probe {
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    use serde_json::Value;
    use zc_contracts::plugins::index::PluginSource;

    use crate::plugins::types::{LoadedPlugin, plugin_manifest_from_record};

    /// A directory beside the test executable, empty at the first call of a process.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the executable stands in a directory")
            .join(format!("plugins-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("an old scratch directory can be removed");
        }
        std::fs::create_dir_all(&dir).expect("a scratch directory can be created");
        dir
    }

    /// Writes the `files`, `dirs` and `links` of a recorded tree below `root`.
    pub(crate) fn build_tree(root: &Path, tree: &Value) {
        let parent = |path: &Path| {
            let parent = path.parent().expect("a path below the root");
            std::fs::create_dir_all(parent).expect("a directory");
        };
        std::fs::create_dir_all(root).expect("a directory");
        for (path, text) in tree["files"].as_object().expect("files") {
            parent(&root.join(path));
            std::fs::write(root.join(path), text.as_str().expect("a text")).expect("a file");
        }
        for path in tree["dirs"].as_array().expect("dirs") {
            std::fs::create_dir_all(root.join(path.as_str().expect("a path")))
                .expect("a directory");
        }
        for (path, target) in tree["links"].as_object().expect("links") {
            parent(&root.join(path));
            symlink(target.as_str().expect("a target"), root.join(path)).expect("a link");
        }
    }

    fn parts_record() -> impl Iterator<Item = Value> {
        include_str!("../../../../lanes/t23/plugin_parts_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a JSON row"))
    }

    /// The options and environments of plugin_parts_probe.out.
    pub(crate) fn parts_variables() -> Vec<Value> {
        let head = parts_record().next().expect("a first line");
        head["variables"].as_array().expect("variables").clone()
    }

    /// A case of plugin_parts_probe.out with its tree on disk.
    pub(crate) struct PartsCase {
        pub(crate) loaded: LoadedPlugin,
        row: Value,
        root: PathBuf,
    }

    impl PartsCase {
        /// A path of the case's scratch directory.
        pub(crate) fn scratch(&self, name: &str) -> String {
            self.root.join(name).display().to_string()
        }

        /// Compares `result` with the recorded one; the scratch directory is SCRATCH in both.
        pub(crate) fn assert(&self, key: &str, result: &Value) {
            let actual = serde_json::to_string(result)
                .expect("a JSON text")
                .replace(&self.root.display().to_string(), "SCRATCH");
            let expected = serde_json::to_string(&self.row[key]).expect("a JSON text");
            let actual: Value = serde_json::from_str(&actual).expect("a JSON value");
            let expected: Value = serde_json::from_str(&expected).expect("a JSON value");
            assert_eq!(actual, expected, "{} {key}", self.row["case"]);
        }
    }

    /// The 36 cases of plugin_parts_probe.out; `test` names the scratch directory.
    pub(crate) fn parts(test: &str) -> Vec<PartsCase> {
        let root = scratch(test);
        let cases: Vec<PartsCase> = parts_record()
            .skip(1)
            .map(|row| {
                let plugin_root = root.join(row["case"].as_str().expect("a name"));
                build_tree(&plugin_root, &row);
                let marketplace = row["marketplace"].as_str().expect("a marketplace");
                let manifest = plugin_manifest_from_record(
                    row["manifest"].as_object().expect("a manifest"),
                    "demo".to_string(),
                    Some("1.0.0".to_string()),
                );
                let loaded = LoadedPlugin {
                    id: format!("demo@{marketplace}"),
                    manifest,
                    manifest_path: plugin_root.join("plugin.json").display().to_string(),
                    marketplace: marketplace.to_string(),
                    root_path: plugin_root.display().to_string(),
                    source: PluginSource::Cache,
                };
                let root = root.clone();
                PartsCase { loaded, row, root }
            })
            .collect();
        assert_eq!(cases.len(), 36);
        cases
    }

    /// The `[function, input, result]` rows of `function` in lanes/t23/plugin_leaves_probe.out;
    /// `count` is how many there are.
    pub(crate) fn rows(function: &str, count: usize) -> Vec<(Value, Value)> {
        let record = include_str!("../../../../lanes/t23/plugin_leaves_probe.out");
        let rows: Vec<(Value, Value)> = record
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row[0] == function)
            .map(|row| (row[1].clone(), row[2].clone()))
            .collect();
        assert_eq!(rows.len(), count, "{function}");
        rows
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::probe::rows;
    use super::*;

    #[test]
    fn values_and_paths_are_read_as_the_original_reads_them() {
        for (input, expected) in rows("resolveInside", 19) {
            let text = |index: usize| input[index].as_str().expect("a path");
            assert_eq!(json!(resolve_inside(text(0), text(1))), expected, "{input}");
        }
        for (input, expected) in rows("sanitizePluginId", 6) {
            let id = input.as_str().expect("an id");
            assert_eq!(json!(sanitize_plugin_id(id)), expected, "{input}");
        }
        for (input, expected) in rows("parsePathList", 6) {
            assert_eq!(json!(parse_path_list(Some(&input))), expected, "{input}");
        }
        for (input, expected) in rows("appendPluginSourceCleanupError", 2) {
            let primary = PluginError::new(input[0].as_str().expect("a message"));
            let cleanup = input[1].as_str().map(PluginError::new);
            let error = append_plugin_source_cleanup_error(primary, cleanup.as_ref());
            assert_eq!(json!(error.message), expected, "{input}");
        }
    }

    #[test]
    fn a_cleanup_is_tried_until_it_works() {
        let mut tries = 0;
        let error = cleanup_with_delays(
            || {
                tries += 1;
                if tries < 3 {
                    Err(PluginError::new(format!("try {tries}")))
                } else {
                    Ok(())
                }
            },
            &[0, 0, 0],
        );
        assert_eq!((tries, error), (3, None));
        let failed = cleanup_with_delays(|| Err(PluginError::new("busy")), &[0, 1]);
        assert_eq!(failed, Some(PluginError::new("busy")));
    }

    #[test]
    fn relative_paths_are_those_of_node() {
        assert_eq!(relative("/a/b", "/a/b"), "");
        assert_eq!(relative("/a/b", "/a/c/d"), "../c/d");
        assert_eq!(relative("/", "/a"), "a");
        assert_eq!(relative("/a/b", "/a"), "..");
    }
}
