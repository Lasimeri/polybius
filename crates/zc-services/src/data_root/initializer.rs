//! Port of `packages/services/src/data-root/initializer.ts` (331 lines): the one place that
//! decides whether the data root is legitimate, writes its marker, backs up a conflicting root
//! and runs a migration.
//!
//! Rules of the original: nothing is written into the real root before its marker exists (a
//! pending decision redirects every data path to a diagnostic root of the process); the desktop
//! asks about an old, unowned or corrupt root; the CLI and the servers apply the action of the
//! environment (fresh, migrate, fail); a conflicting directory is backed up as a whole, never
//! deleted or merged.
//!
//! Deviations (ruling R-ROOT-5, lanes/t23/STATUS.md):
//! - A data root that exists WITHOUT a marker file is adopted: the marker is written in place,
//!   nothing is moved, whatever the action says. Every root on a user's machine today was made by
//!   earlier builds of this program, which wrote no marker. A marker that names another product
//!   or cannot be read is handled as in the original. `execute_data_root_import` is a user's
//!   explicit order and backs up any existing root, as in the original.
//! - No old data root is looked for (`migration::LEGACY_DATA_ROOT_DIR_NAMES` is empty).
//!
//! Other differences: the action variable is read through `zc_shared::port_env`, so this
//! program's own name of it wins; the diagnostic root's parent is named after this program;
//! errors are texts.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use zc_json::date::to_iso;
use zc_json::number::is_js_whitespace;
use zc_shared::data_root::{
    DATA_ROOT_MANIFEST_SCHEMA_VERSION, DATA_ROOT_PRODUCT_ID, DataRootManifest,
    DataRootManifestCreatedBy, DataRootManifestMigrationMode,
};

use super::migration::{
    ExecuteDataRootCopyMigrationInput, LEGACY_DATA_ROOT_DIR_NAMES, cleanup_stale_migration_staging,
    discover_candidates_named, execute_data_root_copy_migration,
};
use super::ownership::{
    forfeit_conflicting_data_root, forfeit_data_root_by_label, now_ms, read_data_root_status,
    write_data_root_manifest,
};
use super::types::{
    DataRootInitResult, DataRootInitializedBy, DataRootMigrationProgress, DataRootMigrationResult,
    DataRootNonInteractiveAction, DataRootStatus, LegacyDataRootCandidate,
};
use crate::logger::service_logger::{ServiceLoggerOptions, create_service_logger};
use crate::paths::{get_data_base_dir, set_data_root_path_override};

/// A diagnostic root older than this is cleaned up (its process may have been killed).
const DIAGNOSTIC_ROOT_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const DIAGNOSTIC_ROOT_PARENT: &str = "polybius-startup";
/// The original's name of the action variable.
const DATA_ROOT_ACTION_ENV: &str = "ZCODIUM_DATA_ROOT_ACTION";

static ACTIVE_DIAGNOSTIC_ROOT: Mutex<Option<String>> = Mutex::new(None);

fn active_diagnostic_root() -> std::sync::MutexGuard<'static, Option<String>> {
    ACTIVE_DIAGNOSTIC_ROOT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `getActiveDiagnosticRoot()`: where this process writes while a decision is pending.
pub fn get_active_diagnostic_root() -> Option<String> {
    active_diagnostic_root().clone()
}

/// Creates a directory for this user only. A diagnostic root holds real user data (sessions,
/// logs), and a shared temporary directory would make it readable to others; a mode that cannot
/// be tightened (another user's directory) is left as it is.
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700).create(path)?;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
        Ok(())
    }
    #[cfg(not(unix))]
    builder.create(path)
}

fn cleanup_stale_diagnostic_roots(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let age = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok());
        if age.is_some_and(|age| age > DIAGNOSTIC_ROOT_TTL) {
            // One entry that cannot be removed does not stop the start.
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// `enterPendingDiagnosticMode()`: `temporary` is `os.tmpdir()`.
fn enter_pending_diagnostic_mode(temporary: &Path) -> Result<String, String> {
    let mut active = active_diagnostic_root();
    let root = match active.as_ref() {
        Some(root) => root.clone(),
        None => {
            let parent = temporary.join(DIAGNOSTIC_ROOT_PARENT);
            create_private_dir(&parent).map_err(|error| error.to_string())?;
            cleanup_stale_diagnostic_roots(&parent);
            let root = parent.join(std::process::id().to_string());
            create_private_dir(&root).map_err(|error| error.to_string())?;
            root.display().to_string()
        }
    };
    set_data_root_path_override(Some(&root));
    *active = Some(root.clone());
    Ok(root)
}

/// `releasePendingDiagnosticMode()`: the data paths point at the real root again.
pub fn release_pending_diagnostic_mode() {
    if active_diagnostic_root().take().is_some() {
        set_data_root_path_override(None);
    }
}

/// `InitializeDataRootInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitializeDataRootInput {
    /// `baseDir`: `get_data_base_dir()` when absent.
    pub base_dir: Option<String>,
    /// `createdBy`.
    pub created_by: DataRootManifestCreatedBy,
    /// `appVersion`.
    pub app_version: String,
}

impl InitializeDataRootInput {
    fn base_dir(&self) -> String {
        self.base_dir.clone().unwrap_or_else(get_data_base_dir)
    }
}

fn build_manifest(input: &InitializeDataRootInput) -> DataRootManifest {
    DataRootManifest {
        product: DATA_ROOT_PRODUCT_ID.to_string(),
        schema_version: DATA_ROOT_MANIFEST_SCHEMA_VERSION,
        created_by: input.created_by,
        created_at: to_iso(now_ms()),
        first_seen_version: input.app_version.clone(),
        migration: None,
    }
}

/// What `initializeFreshDataRoot` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshDataRoot {
    /// `baseDir`.
    pub base_dir: String,
    /// `manifestPath`.
    pub manifest_path: String,
    /// `forfeitedRoot`.
    pub forfeited_root: Option<String>,
    /// Not in the original: an existing root without a marker was adopted.
    pub adopted: bool,
}

/// `initializeFreshDataRoot(input)`: backs up a conflicting root, then writes the marker. A root
/// without a marker is not a conflict (see the module text).
pub fn initialize_fresh_data_root(
    input: &InitializeDataRootInput,
) -> Result<FreshDataRoot, String> {
    let base_dir = input.base_dir();
    let status = read_data_root_status(&base_dir);
    let adopted = status.is_unmarked();
    let forfeited_root = match &status {
        DataRootStatus::Unowned { .. } | DataRootStatus::Corrupt { .. } if !adopted => {
            forfeit_conflicting_data_root(&base_dir, &status).map_err(|error| error.to_string())?
        }
        _ => None,
    };
    let manifest_path = write_data_root_manifest(&base_dir, &build_manifest(input))
        .map_err(|error| error.to_string())?;
    Ok(FreshDataRoot {
        base_dir,
        manifest_path,
        forfeited_root,
        adopted,
    })
}

fn initialized_fresh(input: &InitializeDataRootInput) -> Result<DataRootInitResult, String> {
    let fresh = initialize_fresh_data_root(input)?;
    release_pending_diagnostic_mode();
    Ok(DataRootInitResult::Initialized {
        base_dir: fresh.base_dir,
        initialized_by: if fresh.adopted {
            DataRootInitializedBy::Adoption
        } else {
            DataRootInitializedBy::Fresh
        },
        forfeited_root: fresh.forfeited_root,
    })
}

/// `initializeDataRootInteractive(input)`: the desktop's start. Normal is ready; absent without
/// an old root is initialized; everything else is pending until the decision window answers.
pub fn initialize_data_root_interactive(
    input: &InitializeDataRootInput,
) -> Result<DataRootInitResult, String> {
    interactive_with(input, LEGACY_DATA_ROOT_DIR_NAMES, &std::env::temp_dir())
}

fn interactive_with(
    input: &InitializeDataRootInput,
    legacy_names: &[&str],
    temporary: &Path,
) -> Result<DataRootInitResult, String> {
    let base_dir = input.base_dir();
    cleanup_stale_migration_staging(&base_dir);
    let status = read_data_root_status(&base_dir);
    match &status {
        DataRootStatus::Normal { .. } => {
            release_pending_diagnostic_mode();
            return Ok(DataRootInitResult::Ready { base_dir, status });
        }
        DataRootStatus::Absent => {
            if discover_candidates_named(&base_dir, legacy_names).is_empty() {
                return initialized_fresh(input);
            }
        }
        _ if status.is_unmarked() => return initialized_fresh(input),
        _ => {}
    }
    enter_pending_diagnostic_mode(temporary)?;
    Ok(DataRootInitResult::Pending { base_dir, status })
}

/// `resolveDataRootActionFromEnv(env)`: an unknown value is reported and counts as fresh, so a
/// misspelled variable never blocks the start.
pub fn resolve_data_root_action_from_env(value: Option<&str>) -> DataRootNonInteractiveAction {
    let raw = value
        .map(|value| value.trim_matches(is_js_whitespace).to_lowercase())
        .unwrap_or_default();
    match raw.as_str() {
        "migrate" => DataRootNonInteractiveAction::Migrate,
        "fail" => DataRootNonInteractiveAction::Fail,
        "" | "fresh" => DataRootNonInteractiveAction::Fresh,
        _ => {
            create_service_logger("data-root", ServiceLoggerOptions::default()).warn(
                None,
                &[&format!("未知 {DATA_ROOT_ACTION_ENV}={raw}，按 fresh 处理")],
            );
            DataRootNonInteractiveAction::Fresh
        }
    }
}

/// `resolveDataRootActionFromEnv()` of the process environment.
pub fn resolve_data_root_action_from_process_env() -> DataRootNonInteractiveAction {
    resolve_data_root_action_from_env(
        zc_shared::port_env::process_var(DATA_ROOT_ACTION_ENV).as_deref(),
    )
}

/// `initializeDataRootNonInteractive(input)`: the start of the CLI and the servers. Normal is
/// ready, a root without a marker is adopted, everything else follows `action`: fresh backs up
/// and starts anew, migrate copies the old roots (fresh when there is none), fail is an error
/// and writes nothing.
pub fn initialize_data_root_non_interactive(
    input: &InitializeDataRootInput,
    action: DataRootNonInteractiveAction,
) -> Result<DataRootInitResult, String> {
    non_interactive_with(input, action, LEGACY_DATA_ROOT_DIR_NAMES)
}

fn non_interactive_with(
    input: &InitializeDataRootInput,
    action: DataRootNonInteractiveAction,
    legacy_names: &[&str],
) -> Result<DataRootInitResult, String> {
    let base_dir = input.base_dir();
    cleanup_stale_migration_staging(&base_dir);
    let status = read_data_root_status(&base_dir);
    if matches!(status, DataRootStatus::Normal { .. }) {
        release_pending_diagnostic_mode();
        return Ok(DataRootInitResult::Ready { base_dir, status });
    }
    if status.is_unmarked() {
        return initialized_fresh(input);
    }
    if action == DataRootNonInteractiveAction::Fail {
        return Err(format!(
            "数据根 {base_dir} 状态异常（{}），{DATA_ROOT_ACTION_ENV}=fail 下拒绝启动",
            status.kind()
        ));
    }
    let candidates = discover_candidates_named(&base_dir, legacy_names);
    if action == DataRootNonInteractiveAction::Migrate && !candidates.is_empty() {
        execute_data_root_copy_migration(&ExecuteDataRootCopyMigrationInput {
            candidates: &candidates,
            created_by: input.created_by,
            app_version: &input.app_version,
            mode: DataRootManifestMigrationMode::Copy,
            on_progress: None,
            is_cancelled: None,
        })
        .map_err(|failure| format!("旧数据迁移失败: {}", failure.error))?;
        if !matches!(
            read_data_root_status(&base_dir),
            DataRootStatus::Normal { .. }
        ) {
            return Err(format!("迁移完成但数据根未合法化: {base_dir}"));
        }
        release_pending_diagnostic_mode();
        return Ok(DataRootInitResult::Initialized {
            base_dir,
            initialized_by: DataRootInitializedBy::Migration,
            forfeited_root: None,
        });
    }
    initialized_fresh(input)
}

/// `ExecuteDesktopMigrationInput`.
pub struct ExecuteDesktopMigrationInput<'a> {
    /// `baseDir`.
    pub base_dir: &'a str,
    /// `candidates`.
    pub candidates: &'a [LegacyDataRootCandidate],
    /// `createdBy`.
    pub created_by: DataRootManifestCreatedBy,
    /// `appVersion`.
    pub app_version: &'a str,
    /// `onProgress`.
    pub on_progress: Option<&'a dyn Fn(&DataRootMigrationProgress)>,
    /// `isCancelled`.
    pub is_cancelled: Option<&'a dyn Fn() -> bool>,
}

impl ExecuteDesktopMigrationInput<'_> {
    fn migrate(&self, mode: DataRootManifestMigrationMode) -> DataRootMigrationResult {
        execute_data_root_copy_migration(&ExecuteDataRootCopyMigrationInput {
            candidates: self.candidates,
            created_by: self.created_by,
            app_version: self.app_version,
            mode,
            on_progress: self.on_progress,
            is_cancelled: self.is_cancelled,
        })
    }
}

/// `executeDesktopDataRootMigration(input)`: the decision window chose the migration.
pub fn execute_desktop_data_root_migration(
    input: &ExecuteDesktopMigrationInput<'_>,
) -> DataRootMigrationResult {
    input.migrate(DataRootManifestMigrationMode::Copy)
}

/// `executeDesktopFreshStart(input)`: the decision window chose a new start.
pub fn execute_desktop_fresh_start(
    input: &InitializeDataRootInput,
) -> Result<FreshDataRoot, String> {
    initialize_fresh_data_root(input)
}

/// What `executeDataRootImport` returns: `backup_root` belongs to both outcomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRootImport {
    /// `backupRoot`.
    pub backup_root: Option<String>,
    /// `ok`, `migratedBases`, `error`, `cancelled`.
    pub outcome: DataRootMigrationResult,
}

/// `executeDataRootImport(input)`: the settings page imports again: the present root is renamed
/// to `<root>.import-<time>` and kept, then the old root is copied to its place.
pub fn execute_data_root_import(input: &ExecuteDesktopMigrationInput<'_>) -> DataRootImport {
    match forfeit_data_root_by_label(input.base_dir, "import") {
        Ok(backup_root) => DataRootImport {
            backup_root,
            outcome: input.migrate(DataRootManifestMigrationMode::Import),
        },
        Err(error) => DataRootImport {
            backup_root: None,
            outcome: Err(super::types::DataRootMigrationFailure {
                error: error.to_string(),
                cancelled: false,
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::os::unix::fs::PermissionsExt;

    use serde_json::{Map, Value, json};
    use zc_regex::JsRegex;
    use zc_shared::data_root::{
        DATA_ROOT_MANIFEST_FILE_NAME as MARKER, LEGACY_ZCODE_DATA_ROOT_DIR_NAME as LEGACY,
        ORIGINAL_DATA_ROOT_DIR_NAME as ORIGINAL, ZCODE_DATA_ROOT_DIR_NAME as ROOT, port_names,
    };

    use super::super::migration::collect_legacy_candidate_stats;
    use super::*;

    /// The diagnostic root is state of the process (as in the original), and every start releases
    /// it: the tests that start run one after the other.
    fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        static STARTS: Mutex<()> = Mutex::new(());
        STARTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    struct Scratch(String);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let name = name.replace(|ch: char| !ch.is_ascii_alphanumeric(), "-");
            let dir = std::env::current_exe()
                .expect("the test executable")
                .parent()
                .expect("its directory")
                .join(format!("t23-data-root-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("a scratch directory");
            Scratch(dir.display().to_string())
        }

        fn put(&self, path: &str, text: &str, mode: u32) {
            let path = Path::new(&self.0).join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            std::fs::write(&path, text).expect("a file");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("mode");
        }

        fn legacy(&self) {
            self.put(&format!("{LEGACY}/v2/setting.json"), "{\"a\":1}", 0o644);
            self.put(&format!("{LEGACY}/v2/setting.json.lock"), "l", 0o644);
            self.put(&format!("{LEGACY}/v2/cred.json"), "secret", 0o600);
            self.put(&format!("{LEGACY}/x.lock"), "l", 0o644);
            self.put(&format!("{LEGACY}/.DS_Store"), "d", 0o644);
            self.put(&format!("{LEGACY}/deep/er/f.txt"), "deep", 0o644);
            let legacy = Path::new(&self.0).join(LEGACY);
            std::os::unix::fs::symlink("v2", legacy.join("link")).expect("a link");
            std::fs::set_permissions(legacy.join("deep"), std::fs::Permissions::from_mode(0o700))
                .expect("mode");
        }

        /// The states of lanes/t23/data_root_probe.ts.
        fn state(&self, name: &str) {
            let marker = |product: &str, version: u32| {
                format!(
                    "{{\"product\":\"{product}\",\"schemaVersion\":{version},\"createdBy\":\"cli\",\"createdAt\":\"2026-01-01T00:00:00.000Z\",\"firstSeenVersion\":\"1.0.0\"}}"
                )
            };
            let put_marker = |text: &str| self.put(&format!("{ROOT}/{MARKER}"), text, 0o644);
            match name {
                "absent" => {}
                "absent+legacy" => self.legacy(),
                "normal" => put_marker(&marker(DATA_ROOT_PRODUCT_ID, 1)),
                "no-marker" => self.put(&format!("{ROOT}/v2/keep.txt"), "keep", 0o644),
                "no-marker+legacy" => {
                    self.put(&format!("{ROOT}/v2/keep.txt"), "keep", 0o644);
                    self.legacy();
                }
                "foreign" => {
                    put_marker(&marker("other", 1));
                    self.put(&format!("{ROOT}/keep.txt"), "keep", 0o644);
                }
                "unreadable" => put_marker("not json"),
                "newer" => put_marker(&marker(DATA_ROOT_PRODUCT_ID, 2)),
                other => panic!("unknown state {other}"),
            }
        }

        fn mask(&self, text: &str) -> String {
            let mut text = text.replace(&self.0, "<base>");
            for (pattern, name) in [
                (r"\d{8}-\d{6}", "<ts>"),
                (r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z", "<iso>"),
                (
                    "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
                    "<uuid>",
                ),
            ] {
                let pattern = JsRegex::new(pattern, "g").expect("a pattern");
                text = pattern.replace_all(&text, name);
            }
            text
        }

        fn tree(&self) -> Value {
            fn walk(scratch: &Scratch, dir: &Path, prefix: &str, out: &mut Map<String, Value>) {
                for entry in std::fs::read_dir(dir).expect("a directory").flatten() {
                    let name = entry.file_name().display().to_string();
                    let metadata = entry.metadata().expect("metadata");
                    let mode = format!("{:o}", metadata.permissions().mode() & 0o777);
                    let key = scratch.mask(&format!("{prefix}{name}"));
                    if metadata.is_symlink() {
                        out.insert(key, json!("link"));
                    } else if metadata.is_dir() {
                        out.insert(format!("{key}/"), json!(mode));
                        walk(scratch, &entry.path(), &format!("{prefix}{name}/"), out);
                    } else {
                        let text = std::fs::read_to_string(entry.path()).expect("a file");
                        out.insert(key, json!([scratch.mask(&text), mode]));
                    }
                }
            }
            let mut out = Map::new();
            walk(self, Path::new(&self.0), "", &mut out);
            Value::Object(out)
        }

        fn masked(&self, value: Value) -> Value {
            serde_json::from_str(&self.mask(&value.to_string())).expect("masked JSON")
        }
    }

    fn input(base_dir: &str) -> InitializeDataRootInput {
        InitializeDataRootInput {
            base_dir: Some(base_dir.to_string()),
            created_by: DataRootManifestCreatedBy::Cli,
            app_version: "9.9.9".to_string(),
        }
    }

    fn outcome<T: serde::Serialize>(result: Result<T, String>) -> Value {
        match result {
            Ok(value) => json!({ "result": value }),
            Err(error) => json!({ "error": error }),
        }
    }

    fn migration_json(result: DataRootMigrationResult) -> Value {
        match result {
            Ok(migrated) => json!({ "ok": true, "migratedBases": migrated.migrated_bases,
                "manifestPaths": migrated.manifest_paths }),
            Err(failure) => json!({ "ok": false, "error": failure.error,
                "cancelled": failure.cancelled }),
        }
    }

    /// Runs one recorded case; `None` for a row of another kind.
    fn run_case(name: &str, scratch: &Scratch) -> Option<Value> {
        let base = scratch.0.as_str();
        let words: Vec<&str> = name.split(' ').collect();
        let migrate = |on_progress: Option<&dyn Fn(&DataRootMigrationProgress)>,
                       is_cancelled: Option<&dyn Fn() -> bool>| {
            migration_json(execute_data_root_copy_migration(
                &ExecuteDataRootCopyMigrationInput {
                    candidates: &discover_candidates_named(base, &[LEGACY]),
                    created_by: DataRootManifestCreatedBy::Cli,
                    app_version: "9.9.9",
                    mode: DataRootManifestMigrationMode::Copy,
                    on_progress,
                    is_cancelled,
                },
            ))
        };
        Some(match words.as_slice() {
            ["status", state] => {
                scratch.state(state);
                json!({ "result": read_data_root_status(base) })
            }
            ["noninteractive", state, action] => {
                scratch.state(state);
                let action = resolve_data_root_action_from_env(Some(action));
                outcome(non_interactive_with(&input(base), action, &[LEGACY]))
            }
            ["import", state] => {
                scratch.state(state);
                let import = execute_data_root_import(&ExecuteDesktopMigrationInput {
                    base_dir: base,
                    candidates: &discover_candidates_named(base, &[LEGACY]),
                    created_by: DataRootManifestCreatedBy::Desktop,
                    app_version: "9.9.9",
                    on_progress: None,
                    is_cancelled: None,
                });
                let mut value = migration_json(import.outcome);
                value["backupRoot"] = json!(import.backup_root);
                value
                    .as_object_mut()
                    .expect("an object")
                    .remove("manifestPaths");
                json!({ "result": value })
            }
            ["discover", "custom", "base"] => {
                scratch.put(&format!("other/{LEGACY}/f"), "x", 0o644);
                scratch.put(
                    &format!("{LEGACY}/v2/setting.json"),
                    &json!({ "dataBaseDir": format!(" {base}/other ") }).to_string(),
                    0o644,
                );
                json!({ "result": discover_candidates_named(base, &[LEGACY]) })
            }
            ["discover", "same", "base"] => {
                scratch.put(
                    &format!("{LEGACY}/v2/setting.json"),
                    &json!({ "dataBaseDir": base }).to_string(),
                    0o644,
                );
                json!({ "result": discover_candidates_named(base, &[LEGACY]) })
            }
            ["stats"] => {
                scratch.legacy();
                json!({ "result": collect_legacy_candidate_stats(&format!("{base}/{LEGACY}")) })
            }
            ["stats", "missing"] => {
                json!({ "result": collect_legacy_candidate_stats(&format!("{base}/nope")) })
            }
            ["migrate", "nothing"] => json!({ "result": migrate(None, None) }),
            ["migrate", "progress"] => {
                scratch.put(&format!("{LEGACY}/f.txt"), "12345", 0o644);
                let progress = RefCell::new(Vec::new());
                let result = migrate(Some(&|step| progress.borrow_mut().push(json!(step))), None);
                json!({ "result": { "result": result, "progress": progress.into_inner() } })
            }
            ["migrate", "cancelled"] => {
                scratch.put(&format!("{LEGACY}/f.txt"), "12345", 0o644);
                let asked = Cell::new(0);
                let cancelled = || {
                    asked.set(asked.get() + 1);
                    asked.get() > 1
                };
                json!({ "result": migrate(None, Some(&cancelled)) })
            }
            ["stale", "staging"] => {
                scratch.state("normal");
                for age in ["old", "new"] {
                    scratch.put(&format!("{ROOT}.migrating-{age}/f"), "x", 0o644);
                }
                let old = std::fs::File::open(format!("{base}/{ROOT}.migrating-old"))
                    .expect("the old staging directory");
                old.set_modified(SystemTime::now() - Duration::from_secs(7200))
                    .expect("an old time");
                outcome(non_interactive_with(
                    &input(base),
                    DataRootNonInteractiveAction::Fresh,
                    &[LEGACY],
                ))
            }
            _ => return None,
        })
    }

    /// Every row of lanes/t23/data_root_probe.out. The rows of a root without a marker are the
    /// deviation of ruling R-ROOT-5 and are proved by the next test.
    #[test]
    fn the_recorded_cases_give_the_recorded_answers() {
        let _starts = one_at_a_time();
        let record = port_names(include_str!("../../../../lanes/t23/data_root_probe.out"));
        let (mut equal, mut adopted, mut actions) = (0, 0, 0);
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let name = row[0].as_str().expect("a name");
            if name == "action" {
                actions += 1;
                assert_eq!(
                    json!(resolve_data_root_action_from_env(row[1].as_str())),
                    row[2]
                );
                continue;
            }
            if name.starts_with("noninteractive no-marker") {
                adopted += 1;
                continue;
            }
            let scratch = Scratch::new(name);
            let answer = run_case(name, &scratch).expect("a known case");
            assert_eq!(scratch.masked(answer), row[1], "outcome of {name}");
            assert_eq!(scratch.tree(), row[2], "tree of {name}");
            equal += 1;
        }
        assert_eq!((equal, adopted, actions), (42, 6, 6));
    }

    /// The proof ruling R-ROOT-5 asks for, on the public function: (a) a root with files and no
    /// marker, for every action; (b) no root; (c) a foreign marker with the action fail; (d) the
    /// directories of the original beside it stay as they are.
    #[test]
    fn an_unmarked_root_is_adopted_and_nothing_is_moved() {
        use DataRootNonInteractiveAction::{Fail, Fresh, Migrate};
        let _starts = one_at_a_time();
        for action in [Fresh, Migrate, Fail] {
            let scratch = Scratch::new(&format!("proof-a-{action:?}"));
            scratch.state("no-marker+legacy");
            scratch.put(&format!("{ROOT}/cli/config.json"), "{}", 0o600);
            scratch.put(&format!("{ORIGINAL}/v2/x"), "original", 0o600);
            let before = scratch.tree();
            let result = initialize_data_root_non_interactive(&input(&scratch.0), action);
            assert_eq!(
                result,
                Ok(DataRootInitResult::Initialized {
                    base_dir: scratch.0.clone(),
                    initialized_by: DataRootInitializedBy::Adoption,
                    forfeited_root: None,
                })
            );
            let mut after = scratch.tree();
            let marker = after
                .as_object_mut()
                .expect("a tree")
                .remove(&format!("{ROOT}/{MARKER}"));
            assert!(marker.is_some(), "the marker is written");
            assert_eq!(after, before, "every other entry is as it was");
            assert!(matches!(
                initialize_data_root_non_interactive(&input(&scratch.0), action),
                Ok(DataRootInitResult::Ready { .. })
            ));
        }

        let scratch = Scratch::new("proof-b");
        let result = initialize_data_root_non_interactive(&input(&scratch.0), Fresh);
        assert!(matches!(
            result,
            Ok(DataRootInitResult::Initialized {
                initialized_by: DataRootInitializedBy::Fresh,
                forfeited_root: None,
                ..
            })
        ));
        assert!(matches!(
            read_data_root_status(&scratch.0),
            DataRootStatus::Normal { .. }
        ));

        let scratch = Scratch::new("proof-c");
        scratch.state("foreign");
        let before = scratch.tree();
        assert!(initialize_data_root_non_interactive(&input(&scratch.0), Fail).is_err());
        assert_eq!(scratch.tree(), before);
    }

    /// The interactive start (read, not probed): an old root makes the decision pending, and the
    /// data paths point at the diagnostic root until it is released.
    #[test]
    fn a_pending_decision_redirects_the_data_paths() {
        let _starts = one_at_a_time();
        let scratch = Scratch::new("interactive");
        scratch.state("foreign");
        let before = scratch.tree();
        let temporary = Scratch::new("interactive-tmp");
        let result = interactive_with(&input(&scratch.0), &[], Path::new(&temporary.0));
        assert!(matches!(result, Ok(DataRootInitResult::Pending { .. })));
        assert_eq!(scratch.tree(), before);
        let diagnostic = get_active_diagnostic_root().expect("a diagnostic root");
        assert!(diagnostic.starts_with(&temporary.0));
        assert_eq!(crate::paths::get_zcode_data_root_dir(), diagnostic);
        release_pending_diagnostic_mode();
        assert_eq!(get_active_diagnostic_root(), None);
    }
}
