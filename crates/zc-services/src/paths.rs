//! Port of `packages/services/src/paths.ts` (297 lines): the directories of the application's
//! data.
//!
//! Differences from the TypeScript:
//! - The module variables read at load time (`ZCODE_DATA_BASE_DIR`, `ZCODE_DESKTOP_HOME_DIR`,
//!   `HOME`) are read once, at the first use, through `zc_shared::port_env`, so this program's
//!   own names win.
//! - `getProviderWorkspaceConfigDir`: the original names the official client's directory in the
//!   home; this program never reads the original's home directories, so it is `cli` under its own
//!   data root.
//! - `win32.normalize` / `win32.resolve` are carried here for the one comparison
//!   ([`normalize_windows_comparable_path`]); a path without a drive or share is resolved against
//!   the current directory's text.
//! - [`legacy_task_session_snapshot_path_below`] is the port's own: it judges the task's id before
//!   the join. A DEBT: [`get_legacy_task_session_snapshot_path`] joins the id raw, as the original
//!   does, and has 0 callers in the port outside its test (by search). The original's two readers
//!   of that path, importedClaudeHistoryRepair.ts and zcodeTaskServiceAdapter.ts, take the judging
//!   one when they are ported.

use std::io;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use zc_json::number::is_js_whitespace;
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::env_names::read_external_env_var;
use zc_shared::port_env::process_env;
use zc_shared::runtime_env::EnvRecord;
use zc_shared::settings_errors::DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE;

/// `ZCODE_WINDOWS_APP_INSTALL_DIR_ENV`.
pub const ZCODE_WINDOWS_APP_INSTALL_DIR_ENV: &str = "ZCODE_WINDOWS_APP_INSTALL_DIR";

struct EnvironmentDirs {
    /// `envDataBaseDir`.
    data_base_dir: Option<String>,
    /// `defaultDataBaseDir`: a separate desktop development instance names its own home, and the
    /// user-level data root must agree with it.
    default_data_base_dir: String,
}

fn environment_dirs() -> &'static EnvironmentDirs {
    static DIRS: OnceLock<EnvironmentDirs> = OnceLock::new();
    DIRS.get_or_init(|| {
        let env: EnvRecord = process_env();
        let trimmed = |name: &str| non_empty(env.get(name).map(String::as_str));
        EnvironmentDirs {
            data_base_dir: read_external_env_var(&env, "ZCODE_DATA_BASE_DIR"),
            default_data_base_dir: trimmed("ZCODE_DESKTOP_HOME_DIR")
                .or_else(|| trimmed("HOME"))
                .or_else(|| zc_libs::fsx::home_dir().map(|home| home.display().to_string()))
                .unwrap_or_else(|| "/".to_string()),
        }
    })
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn lock(slot: &'static Mutex<Option<String>>) -> MutexGuard<'static, Option<String>> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

static DATA_BASE_DIR: Mutex<Option<String>> = Mutex::new(None);
static DATA_ROOT_OVERRIDE: Mutex<Option<String>> = Mutex::new(None);

/// `isDataBaseDirEnvOverrideActive()`: an explicit data base directory of the environment is the
/// hard border of an isolated run; a custom directory of the settings file (which comes from the
/// real home) may not pull the run back to the real data.
pub fn is_data_base_dir_env_override_active() -> bool {
    environment_dirs().data_base_dir.is_some()
}

/// `setDataBaseDir(dir)`: replaces the home prefix; without effect while the environment decides.
pub fn set_data_base_dir(dir: Option<&str>) {
    if is_data_base_dir_env_override_active() {
        return;
    }
    *lock(&DATA_BASE_DIR) = non_empty(dir);
}

/// `getDataBaseDir()`: `set_data_base_dir`, then the environment, then the home directory (read
/// once: a background task of a service must not follow a later change of `HOME`).
pub fn get_data_base_dir() -> String {
    if let Some(dir) = lock(&DATA_BASE_DIR).clone() {
        return dir;
    }
    let dirs = environment_dirs();
    dirs.data_base_dir
        .clone()
        .unwrap_or_else(|| dirs.default_data_base_dir.clone())
}

/// `setDataRootPathOverride(dir)`: only the data root initializer calls this. While a decision is
/// pending every path points at the diagnostic root of the process, so that nothing is written
/// into the real root before its marker exists.
pub fn set_data_root_path_override(dir: Option<&str>) {
    *lock(&DATA_ROOT_OVERRIDE) = non_empty(dir);
}

/// `path.join(directory, ...parts)` for POSIX paths: empty parts are skipped, `.` and `..` are
/// folded, a trailing separator stays, `.` when nothing is left.
fn join(directory: &str, parts: &[&str]) -> String {
    let filled: Vec<&str> = std::iter::once(directory)
        .chain(parts.iter().copied())
        .filter(|part| !part.is_empty())
        .collect();
    let joined = filled.join("/");
    let absolute = joined.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            ".." if absolute => {}
            other => kept.push(other),
        }
    }
    let folded = kept.join("/");
    let trailing = if joined.ends_with('/') { "/" } else { "" };
    match (absolute, folded.is_empty()) {
        (true, true) => "/".to_string(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

/// `getZCodeDataRootDir()`.
pub fn get_zcode_data_root_dir() -> String {
    if let Some(dir) = lock(&DATA_ROOT_OVERRIDE).clone() {
        return dir;
    }
    join(&get_data_base_dir(), &[ZCODE_DATA_ROOT_DIR_NAME])
}

/// `getConversationWorkspaceDir()`: the working directory of conversations without a project.
pub fn get_conversation_workspace_dir() -> String {
    join(&get_zcode_data_root_dir(), &["workspace", "default"])
}

/// `getAppConfigDir()`.
pub fn get_app_config_dir() -> String {
    join(&get_zcode_data_root_dir(), &["v2"])
}

/// `getExportLogStageDir()`.
pub fn get_export_log_stage_dir() -> String {
    join(&get_zcode_data_root_dir(), &["export-log-stage"])
}

/// `getExportLogDir()`.
pub fn get_export_log_dir() -> String {
    join(&get_zcode_data_root_dir(), &["export-log"])
}

/// `getFeedbackRootDir()`.
pub fn get_feedback_root_dir() -> String {
    join(&get_zcode_data_root_dir(), &["feedback"])
}

/// `getFeedbackAttachmentDir()`.
pub fn get_feedback_attachment_dir() -> String {
    join(&get_feedback_root_dir(), &["attachments"])
}

/// `getFeedbackLogArchiveDir()`.
pub fn get_feedback_log_archive_dir() -> String {
    join(&get_feedback_root_dir(), &["logs"])
}

/// `getGitCheckpointIndexRootDir()`.
pub fn get_git_checkpoint_index_root_dir() -> String {
    join(&get_zcode_data_root_dir(), &["git-checkpoint-index"])
}

/// `getTasksIndexDatabasePath()`.
pub fn get_tasks_index_database_path() -> String {
    join(&get_app_config_dir(), &["tasks-index.sqlite"])
}

/// `getWorkspaceHash(workspacePath, workspaceIdentity)`: the first 12 digits of the SHA-256 of
/// the workspace's key (the identity of a remote workspace, else the path), as the session store
/// names a workspace.
pub fn get_workspace_hash(workspace_path: &str, workspace_identity: Option<&str>) -> String {
    let identity = non_empty(workspace_identity);
    let key = identity.as_deref().unwrap_or(workspace_path);
    ring::digest::digest(&ring::digest::SHA256, key.as_bytes()).as_ref()[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn task_session_dir_below(
    app_config_dir: &str,
    workspace_path: &str,
    workspace_identity: Option<&str>,
) -> String {
    let hash = get_workspace_hash(workspace_path, workspace_identity);
    join(app_config_dir, &["sessions", &hash])
}

fn get_task_session_dir(workspace_path: &str, workspace_identity: Option<&str>) -> String {
    task_session_dir_below(&get_app_config_dir(), workspace_path, workspace_identity)
}

/// The one place that names the file of a session; it joins the id raw.
fn snapshot_path_in(directory: &str, task_id: &str) -> String {
    join(directory, &[&format!("{task_id}.json")])
}

/// `getLegacyTaskSessionSnapshotPath(workspacePath, taskId, workspaceIdentity)`. IT JOINS THE ID
/// RAW, as the original does: an id such as `../x` leads out of the workspace's directory. Whoever
/// has an id from outside calls [`legacy_task_session_snapshot_path_below`].
pub fn get_legacy_task_session_snapshot_path(
    workspace_path: &str,
    task_id: &str,
    workspace_identity: Option<&str>,
) -> String {
    let directory = get_task_session_dir(workspace_path, workspace_identity);
    snapshot_path_in(&directory, task_id)
}

/// The same path below the config directory that is handed in; none for an id that is empty or holds
/// `/` or NUL, judged before the join. What is judged is the segment that is joined, `<id>.json`:
/// the ids `.` and `..` pass, because with `.json` behind them they are the plain file names
/// `..json` and `...json`, as the original writes them. SO THIS IS NOT THE JUDGE OF A BARE SEGMENT:
/// whoever joins an id with nothing behind it refuses `.` and `..` too.
pub(crate) fn legacy_task_session_snapshot_path_below(
    app_config_dir: &str,
    workspace_path: &str,
    task_id: &str,
    workspace_identity: Option<&str>,
) -> Option<String> {
    if task_id.is_empty() || task_id.contains(['/', '\0']) {
        return None;
    }
    let directory = task_session_dir_below(app_config_dir, workspace_path, workspace_identity);
    Some(snapshot_path_in(&directory, task_id))
}

/// `getLegacyDeletedTaskSessionSnapshotPath(workspacePath, taskId, workspaceIdentity)`.
pub fn get_legacy_deleted_task_session_snapshot_path(
    workspace_path: &str,
    task_id: &str,
    workspace_identity: Option<&str>,
) -> String {
    let directory = get_task_session_dir(workspace_path, workspace_identity);
    join(&directory, &[&format!("{task_id}.deleted.json")])
}

/// `getProviderWorkspaceConfigDir()`: see the module text.
pub fn get_provider_workspace_config_dir() -> String {
    join(&get_data_base_dir(), &[ZCODE_DATA_ROOT_DIR_NAME, "cli"])
}

/// `DataBaseDirTargetValidationOptions`.
#[derive(Debug, Clone, Default)]
pub struct DataBaseDirTargetValidationOptions {
    /// `platform`: node's name; the running platform when absent.
    pub platform: Option<String>,
    /// `env`: the process environment when absent.
    pub env: Option<EnvRecord>,
    /// `appInstallDir`.
    pub app_install_dir: Option<String>,
}

/// The `ok: false` side of `DataBaseDirTargetValidationResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForbiddenDataBaseDir {
    /// `code`.
    pub code: &'static str,
    /// `forbiddenDir`.
    pub forbidden_dir: String,
}

/// `readEnvValue(env, key)`: the name in any case, as Windows reads it.
fn read_env_value(env: &EnvRecord, key: &str) -> Option<String> {
    non_empty(env.get(key).map(String::as_str)).or_else(|| {
        env.iter()
            .filter(|(name, _)| name.to_lowercase() == key.to_lowercase())
            .find_map(|(_, value)| non_empty(Some(value)))
    })
}

/// The drive (`C:`) or share (`\\server\share`) of a path with backslashes, and the rest.
fn split_windows_root(path: &str) -> (&str, &str) {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return path.split_at(2);
    }
    if let Some(share) = path.strip_prefix("\\\\") {
        let mut separators = share.match_indices('\\').map(|(at, _)| at + 2);
        if separators.next().is_some() {
            return path.split_at(separators.next().unwrap_or(path.len()));
        }
    }
    ("", path)
}

/// `normalizeWindowsComparablePath(pathValue)`: absolute, `.` and `..` collapsed, no trailing
/// separator, in lower case.
fn normalize_windows_comparable_path(path: &str) -> Option<String> {
    let path = non_empty(Some(path))?.replace('/', "\\");
    if path.trim_end_matches('\\').is_empty() {
        return None;
    }
    let (root, rest) = split_windows_root(&path);
    let rest = if rest.starts_with('\\') || rest.is_empty() {
        rest.to_string()
    } else {
        let current = std::env::current_dir().unwrap_or_default();
        format!(
            "{}\\{rest}",
            current.display().to_string().replace('/', "\\")
        )
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let mut normalized = root.to_string();
    for part in parts {
        normalized.push('\\');
        normalized.push_str(part);
    }
    Some(normalized.to_lowercase())
}

fn is_windows_path_equal_or_inside(path: &str, root: &str) -> bool {
    let (Some(path), Some(root)) = (
        normalize_windows_comparable_path(path),
        normalize_windows_comparable_path(root),
    ) else {
        return false;
    };
    path == root || path.starts_with(&format!("{root}\\"))
}

fn collect_windows_forbidden_app_install_dirs(
    env: &EnvRecord,
    app_install_dir: Option<&str>,
) -> Vec<String> {
    let under = |name: &str, rest: &str| {
        read_env_value(env, name)
            .map(|dir| format!("{}\\{rest}", dir.trim_end_matches(['\\', '/'])))
    };
    let candidates = [
        app_install_dir.map(str::to_string),
        read_env_value(env, ZCODE_WINDOWS_APP_INSTALL_DIR_ENV),
        under("ProgramFiles", "ZCode"),
        under("ProgramFiles(x86)", "ZCode"),
        under("ProgramW6432", "ZCode"),
        under("LOCALAPPDATA", "Programs\\ZCode"),
    ];
    let mut seen = Vec::new();
    let mut result = Vec::new();
    for candidate in candidates.into_iter().flatten() {
        if let Some(normalized) = normalize_windows_comparable_path(&candidate)
            && !seen.contains(&normalized)
        {
            seen.push(normalized);
            result.push(candidate);
        }
    }
    result
}

/// `validateDataBaseDirTarget(targetBaseDir, options)`: on Windows the data may not lie in the
/// application's install directory.
pub fn validate_data_base_dir_target(
    target_base_dir: &str,
    options: &DataBaseDirTargetValidationOptions,
) -> Result<(), ForbiddenDataBaseDir> {
    let is_windows = match options.platform.as_deref() {
        Some(platform) => platform == "win32",
        None => cfg!(windows),
    };
    if !is_windows {
        return Ok(());
    }
    let env = options.env.clone().unwrap_or_else(process_env);
    let forbidden =
        collect_windows_forbidden_app_install_dirs(&env, options.app_install_dir.as_deref())
            .into_iter()
            .find(|dir| is_windows_path_equal_or_inside(target_base_dir, dir));
    match forbidden {
        Some(forbidden_dir) => Err(ForbiddenDataBaseDir {
            code: DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE,
            forbidden_dir,
        }),
        None => Ok(()),
    }
}

/// `copyDataDirectory(oldBaseDir, newBaseDir)`: copies `v2` of one base's data root to
/// another's. Existing files stay as they are; symbolic links are skipped, and so are
/// `setting.json` and the short-lived files of its atomic write (the bootstrap state lives in
/// the default home only).
pub fn copy_data_directory(old_base_dir: &str, new_base_dir: &str) -> io::Result<()> {
    fn copy(source: &Path, destination: &Path) -> io::Result<()> {
        std::fs::create_dir_all(destination)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            let name = entry.file_name();
            let text = name.to_string_lossy();
            let file_type = entry.file_type()?;
            if text == "setting.json" || text.starts_with("setting.json.") || file_type.is_symlink()
            {
                continue;
            }
            let target = destination.join(&name);
            if file_type.is_dir() {
                copy(&entry.path(), &target)?;
            } else if !target.exists() {
                std::fs::copy(entry.path(), &target)?;
            }
        }
        Ok(())
    }
    let v2 = |base_dir: &str| {
        Path::new(base_dir)
            .join(ZCODE_DATA_ROOT_DIR_NAME)
            .join("v2")
    };
    copy(&v2(old_base_dir), &v2(new_base_dir))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Every row of lanes/t23/paths_probe.out.
    #[test]
    fn hashes_and_windows_directories_are_the_recorded_ones() {
        let (mut names, mut windows) = (0, 0);
        for line in include_str!("../../../lanes/t23/paths_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let text = |index: usize| row[1][index].as_str();
            let workspace = text(0).expect("a path");
            if row[0] == "windows" {
                windows += 1;
                let options = DataBaseDirTargetValidationOptions {
                    platform: Some("win32".to_string()),
                    env: Some(serde_json::from_value(row[1][1].clone()).expect("env")),
                    app_install_dir: text(2).map(str::to_string),
                };
                let answer = match validate_data_base_dir_target(workspace, &options) {
                    Ok(()) => json!({ "ok": true }),
                    Err(forbidden) => json!({ "ok": false, "code": forbidden.code,
                        "forbiddenDir": forbidden.forbidden_dir }),
                };
                assert_eq!(answer, row[2], "row {line}");
                continue;
            }
            names += 1;
            let answer = match row[0].as_str() {
                Some("hash") => get_workspace_hash(workspace, text(1)),
                kind => {
                    let task = text(1).expect("a task");
                    let path = if kind == Some("deleted") {
                        get_legacy_deleted_task_session_snapshot_path(workspace, task, text(2))
                    } else {
                        get_legacy_task_session_snapshot_path(workspace, task, text(2))
                    };
                    // The root itself is state of the process that another test redirects.
                    let at = path.find("/v2/sessions/").expect("the sessions directory");
                    format!("<root>{}", &path[at..])
                }
            };
            assert_eq!(Some(answer.as_str()), row[2].as_str(), "row {line}");
        }
        assert_eq!((names, windows), (10, 10));
    }

    /// Node's answers for `join` of one to three parts (lanes/t23/path_join_probe.out). The callers
    /// hand in a base directory as the environment writes it, then one or two names; a task id is
    /// free text, so a later part can hold separators and `..` as well: every row is reachable but
    /// those with an empty later part.
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut reachable) = (0, 0);
        let (mut wrong, mut wrong_reachable) = (Vec::new(), 0);
        for line in include_str!("../../../lanes/t23/path_join_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.is_empty() {
                continue;
            }
            let parts: Vec<&str> = args
                .iter()
                .map(|arg| arg.as_str().expect("a text"))
                .collect();
            let filled = parts.len() > 1 && parts[1..].iter().all(|part| !part.is_empty());
            rows += 1;
            reachable += usize::from(filled);
            let answer = join(parts[0], &parts[1..]);
            if row["out"] != answer.as_str() {
                wrong_reachable += usize::from(filled);
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!((rows, reachable), (1772, 1582));
        assert!(
            wrong.is_empty(),
            "{} wrong, {wrong_reachable} of them reachable, first {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    /// Expected values read from the source, not probed.
    #[test]
    fn the_install_directory_is_forbidden_on_windows_only() {
        let options = |platform: &str| DataBaseDirTargetValidationOptions {
            platform: Some(platform.to_string()),
            env: Some(EnvRecord::from([(
                "PROGRAMFILES".to_string(),
                "C:\\Program Files".to_string(),
            )])),
            app_install_dir: None,
        };
        let inside = "c:/program files/x/../zcode/data/";
        assert_eq!(
            validate_data_base_dir_target(inside, &options("linux")),
            Ok(())
        );
        assert_eq!(
            validate_data_base_dir_target(inside, &options("win32")),
            Err(ForbiddenDataBaseDir {
                code: DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE,
                forbidden_dir: "C:\\Program Files\\ZCode".to_string(),
            })
        );
        assert_eq!(
            validate_data_base_dir_target("C:\\Program Files\\ZCodeX", &options("win32")),
            Ok(())
        );
    }
}
