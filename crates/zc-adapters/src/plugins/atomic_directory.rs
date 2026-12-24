//! Port of `apps/zcode-cli/packages/adapters/src/plugins/atomic-directory.ts`: a directory (or a
//! file) is replaced as a whole. The new content is prepared beside the target, a marker
//! `.<name>.transaction.json` announces the exchange, the old content waits as `.<name>.backup`
//! until the exchange is final, and whoever reads the target next repairs what a dead writer left.
//!
//! Differences:
//! - The original's recovery runs without interruption (one thread). Here the registry of the
//!   active writers is locked for the length of a recovery and while a writer registers, so no
//!   thread can take the backup of a writer that started in between.
//! - Whether the owner of a marker lives is asked of `/proc/<pid>` (the original sends signal 0
//!   and counts `EPERM` as alive: the same answer).
//! - A relative link in the source is copied with its absolute target, as node's `cp` does.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;

use super::helpers::{
    append_plugin_source_cleanup_error, cleanup_plugin_source_best_effort, make_directories,
    make_temporary_directory, path_exists, read_directory, read_text, remove_path,
    resolve_from_cwd, throw_if_aborted,
};
use super::source_errors::PluginError;
use crate::config::file_config_adapter::js_json_parse;
use crate::skills::roots::{basename, dirname, join};

/// The last step before the exchange: it gets the prepared directory.
pub type PrepareStage<'a> = &'a dyn Fn(&str) -> Result<(), PluginError>;

/// What [`activate_directory_atomically`] exchanges.
#[derive(Clone, Copy)]
pub struct ActivateDirectoryAtomicallyInput<'a> {
    /// The state file that names the transaction once it counts (a coordinated exchange).
    pub authority_path: Option<&'a str>,
    /// Changes the prepared copy.
    pub prepare: Option<PrepareStage<'a>>,
    /// Stops the preparation; the exchange itself is not stopped.
    pub cancel: &'a CancelToken,
    /// The directory to copy; an empty one is made without it.
    pub source_path: Option<&'a str>,
    /// The directory to replace.
    pub target_path: &'a str,
}

/// An exchange that has happened and is not final yet.
#[derive(Debug)]
pub struct AtomicDirectoryActivation {
    /// The id the authority state must name.
    pub transaction_id: String,
    backup_path: String,
    settled: bool,
    target_key: String,
    target_moved: bool,
    target_path: String,
    transaction_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtomicMode {
    Coordinated,
    Standalone,
}

/// The part of a transaction a reader needs.
#[derive(Debug, Clone)]
struct AtomicTransaction {
    authority_path: Option<String>,
    had_target: bool,
    mode: AtomicMode,
    transaction_id: String,
}

/// The content of a marker file.
enum AtomicTransactionRecord {
    V1 {
        stage_name: String,
    },
    V2 {
        owner_id: String,
        owner_pid: i64,
        stage_name: String,
        transaction: AtomicTransaction,
    },
}

#[derive(Default)]
struct ActiveWriters {
    reservations: HashSet<String>,
    targets: HashMap<String, AtomicTransaction>,
}

fn active_writers() -> MutexGuard<'static, ActiveWriters> {
    static ACTIVE: OnceLock<Mutex<ActiveWriters>> = OnceLock::new();
    ACTIVE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn atomic_process_owner_id() -> &'static str {
    static OWNER_ID: OnceLock<String> = OnceLock::new();
    OWNER_ID.get_or_init(zc_libs::ids::uuid_v4)
}

/// `backupPath` and `transactionPath` of a target.
fn get_atomic_recovery_paths(target_path: &str) -> (String, String) {
    let parent = dirname(target_path);
    let name = basename(target_path);
    (
        join(&parent, &format!(".{name}.backup")),
        join(&parent, &format!(".{name}.transaction.json")),
    )
}

/// Repairs what an interrupted exchange left at `target_path` and returns the path to read:
/// the target, or the backup while a living writer has not committed.
pub fn recover_atomic_target_sync(target_path: &str) -> Result<String, PluginError> {
    recover_atomic_target(target_path, &active_writers())
}

fn recover_atomic_target(target_path: &str, active: &ActiveWriters) -> Result<String, PluginError> {
    let parent = dirname(target_path);
    let name = basename(target_path);
    let (backup_path, transaction_path) = get_atomic_recovery_paths(target_path);
    let record = read_transaction_record(&transaction_path);

    // The marker only says that an exchange began, not that its writer is gone. A reader that
    // repaired a living one would take its backup or delete its stage; it reads the committed
    // generation instead: the backup until the authority names the transaction, then the target.
    if let Some(transaction) = active.targets.get(&resolve_from_cwd(target_path)) {
        return resolve_live_atomic_read_path(target_path, &backup_path, transaction, active);
    }
    if let Some(AtomicTransactionRecord::V2 {
        owner_id,
        owner_pid,
        transaction,
        ..
    }) = &record
        && is_atomic_transaction_owner_alive(owner_id, *owner_pid)
    {
        return resolve_live_atomic_read_path(target_path, &backup_path, transaction, active);
    }

    let coordinated = match &record {
        Some(AtomicTransactionRecord::V2 { transaction, .. })
            if transaction.mode == AtomicMode::Coordinated =>
        {
            Some(transaction)
        }
        _ => None,
    };
    if let Some(transaction) = coordinated {
        let committed = match &transaction.authority_path {
            Some(path) => {
                authority_contains_transaction(path, &transaction.transaction_id, active)?
            }
            None => false,
        };
        if committed {
            if path_exists(target_path) && path_exists(&backup_path) {
                remove_path(&backup_path)?;
            } else if !path_exists(target_path) && path_exists(&backup_path) {
                // The authority is written after the exchange; should the disk say otherwise, a
                // whole generation comes first.
                rename(&backup_path, target_path)?;
            }
        } else if path_exists(&backup_path) {
            remove_path(target_path)?;
            rename(&backup_path, target_path)?;
        } else if !transaction.had_target {
            remove_path(target_path)?;
        }
    } else if path_exists(&backup_path) {
        if path_exists(target_path) {
            remove_path(&backup_path)?;
        } else {
            rename(&backup_path, target_path)?;
        }
    }

    let stage_name = match &record {
        Some(
            AtomicTransactionRecord::V1 { stage_name }
            | AtomicTransactionRecord::V2 { stage_name, .. },
        ) => stage_name.as_str(),
        None => "",
    };
    if stage_name.starts_with(&format!(".{name}.stage-")) {
        remove_path(&join(&parent, stage_name))?;
    }
    remove_path(&transaction_path)?;
    Ok(target_path.to_string())
}

fn read_transaction_record(transaction_path: &str) -> Option<AtomicTransactionRecord> {
    let parsed = js_json_parse(&read_text(transaction_path).ok()?).ok()?;
    let text = |key: &str| parsed.get(key).and_then(Value::as_str).map(str::to_string);
    let stage_name = text("stageName")?;
    match parsed.get("version").and_then(Value::as_i64)? {
        1 => Some(AtomicTransactionRecord::V1 { stage_name }),
        2 => {
            let owner_pid = parsed.get("ownerPid").and_then(Value::as_i64)?;
            let mode = match parsed.get("mode").and_then(Value::as_str)? {
                "coordinated" => AtomicMode::Coordinated,
                "standalone" => AtomicMode::Standalone,
                _ => return None,
            };
            let authority_path = match parsed.get("authorityPath") {
                None => None,
                Some(Value::String(path)) => Some(path.clone()),
                Some(_) => return None,
            };
            (owner_pid > 0).then_some(AtomicTransactionRecord::V2 {
                owner_id: text("ownerId")?,
                owner_pid,
                stage_name,
                transaction: AtomicTransaction {
                    authority_path,
                    had_target: parsed.get("hadTarget").and_then(Value::as_bool)?,
                    mode,
                    transaction_id: text("transactionId")?,
                },
            })
        }
        _ => None,
    }
}

fn resolve_live_atomic_read_path(
    target_path: &str,
    backup_path: &str,
    transaction: &AtomicTransaction,
    active: &ActiveWriters,
) -> Result<String, PluginError> {
    if transaction.mode == AtomicMode::Coordinated
        && let Some(authority_path) = &transaction.authority_path
        && authority_contains_transaction(authority_path, &transaction.transaction_id, active)?
    {
        return Ok(target_path.to_string());
    }
    if !path_exists(backup_path) && transaction.had_target && path_exists(target_path) {
        return Ok(target_path.to_string());
    }
    Ok(backup_path.to_string())
}

fn is_atomic_transaction_owner_alive(owner_id: &str, owner_pid: i64) -> bool {
    if owner_pid == i64::from(std::process::id()) {
        return owner_id == atomic_process_owner_id();
    }
    path_exists(&format!("/proc/{owner_pid}"))
}

/// Whether an object anywhere in the authority file has `cacheTransactionId` with this id.
fn authority_contains_transaction(
    authority_path: &str,
    transaction_id: &str,
    active: &ActiveWriters,
) -> Result<bool, PluginError> {
    let readable = recover_atomic_target(authority_path, active)?;
    let Some(value) = read_text(&readable)
        .ok()
        .and_then(|text| js_json_parse(&text).ok())
    else {
        return Ok(false);
    };
    let mut pending = vec![&value];
    while let Some(current) = pending.pop() {
        match current {
            Value::Object(members) => {
                let id = members.get("cacheTransactionId").and_then(Value::as_str);
                if id == Some(transaction_id) {
                    return Ok(true);
                }
                pending.extend(members.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    Ok(false)
}

fn write_atomic_transaction(
    target_path: &str,
    stage_path: &str,
    transaction: &AtomicTransaction,
) -> Result<(), PluginError> {
    let (_, transaction_path) = get_atomic_recovery_paths(target_path);
    let mut record = Map::new();
    if let Some(authority_path) = &transaction.authority_path {
        record.insert("authorityPath".to_string(), json!(authority_path));
    }
    let mode = match transaction.mode {
        AtomicMode::Coordinated => "coordinated",
        AtomicMode::Standalone => "standalone",
    };
    for (key, value) in [
        ("hadTarget", json!(transaction.had_target)),
        ("mode", json!(mode)),
        ("ownerId", json!(atomic_process_owner_id())),
        ("ownerPid", json!(std::process::id())),
        ("stageName", json!(basename(stage_path))),
        ("transactionId", json!(transaction.transaction_id)),
        ("version", json!(2)),
    ] {
        record.insert(key.to_string(), value);
    }
    let content = format!(
        "{}\n",
        zc_json::stringify::to_string(&Value::Object(record))
    );
    // The registry of this process knows nothing of other processes that write. The marker is
    // created exclusively, so a second one cannot replace the owner and the backup of the first.
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&transaction_path)
        .and_then(|mut file| file.write_all(content.as_bytes()));
    written.map_err(|error| {
        let cause = PluginError::system(&error, "open", &transaction_path);
        if cause.code() == Some("EEXIST") {
            already_active(target_path).with_cause(cause)
        } else {
            cause
        }
    })
}

fn already_active(target_path: &str) -> PluginError {
    PluginError::new(format!(
        "Atomic directory activation is already active: {target_path}"
    ))
}

/// Replaces a directory and keeps nothing to go back to.
pub fn replace_directory_atomically(
    input: &ActivateDirectoryAtomicallyInput<'_>,
) -> Result<(), PluginError> {
    activate_directory_atomically(input)?.finalize();
    Ok(())
}

/// Puts the prepared directory in the place of the target. The old one stays as the backup until
/// the caller ends the exchange with `finalize` or `rollback`.
pub fn activate_directory_atomically(
    input: &ActivateDirectoryAtomicallyInput<'_>,
) -> Result<AtomicDirectoryActivation, PluginError> {
    throw_if_aborted(input.cancel)?;
    let parent = dirname(input.target_path);
    make_directories(&parent)?;
    recover_atomic_target_sync(input.target_path)?;
    let name = basename(input.target_path);
    let staging_container = make_temporary_directory(&join(&parent, &format!(".{name}.stage-")))?;
    let target_key = resolve_from_cwd(input.target_path);

    let mut progress = Progress::default();
    // The backup and the marker have fixed names, so there is one writer. A second one would
    // replace the owner in memory and delete the first one's marker in its cleanup.
    let reserved = active_writers().reservations.insert(target_key.clone());
    let result = if reserved {
        exchange(input, &staging_container, &target_key, &mut progress)
    } else {
        Err(already_active(input.target_path))
    };
    if result.is_err() {
        cleanup_plugin_source_best_effort(|| remove_path(&staging_container));
        if progress.transaction_written && !progress.target_moved {
            let (_, transaction_path) = get_atomic_recovery_paths(input.target_path);
            cleanup_plugin_source_best_effort(|| remove_path(&transaction_path));
        }
        if reserved {
            let mut active = active_writers();
            active.targets.remove(&target_key);
            active.reservations.remove(&target_key);
        }
    }
    result
}

/// How far an exchange came.
#[derive(Default)]
struct Progress {
    target_moved: bool,
    transaction_written: bool,
}

fn exchange(
    input: &ActivateDirectoryAtomicallyInput<'_>,
    staging_container: &str,
    target_key: &str,
    progress: &mut Progress,
) -> Result<AtomicDirectoryActivation, PluginError> {
    let staged_path = join(staging_container, "content");
    let (backup_path, transaction_path) = get_atomic_recovery_paths(input.target_path);
    // A marketplace from an address or from the settings is a manifest without a source tree; it
    // goes through the same generations and the same way back.
    match input.source_path {
        Some(source_path) => copy_path(source_path, &staged_path)?,
        None => make_directories(&staged_path)?,
    }
    if let Some(prepare) = input.prepare {
        prepare(&staged_path)?;
    }
    throw_if_aborted(input.cancel)?;

    // Deleting the target before the copy once lost the last usable cache when the copy failed.
    // The stage is complete before the exchange, and the exchange answers no cancellation.
    let transaction = AtomicTransaction {
        authority_path: input
            .authority_path
            .filter(|path| !path.is_empty())
            .map(resolve_from_cwd),
        had_target: path_exists(input.target_path),
        mode: match input.authority_path {
            Some(path) if !path.is_empty() => AtomicMode::Coordinated,
            _ => AtomicMode::Standalone,
        },
        transaction_id: zc_libs::ids::uuid_v4(),
    };
    active_writers()
        .targets
        .insert(target_key.to_string(), transaction.clone());
    write_atomic_transaction(input.target_path, staging_container, &transaction)?;
    progress.transaction_written = true;
    if transaction.had_target {
        rename(input.target_path, &backup_path)?;
        progress.target_moved = true;
    }
    if let Err(error) = rename(&staged_path, input.target_path) {
        if progress.target_moved && !path_exists(input.target_path) {
            if let Err(rollback_error) = rename(&backup_path, input.target_path) {
                return Err(append_plugin_source_cleanup_error(
                    error,
                    Some(&rollback_error),
                ));
            }
            progress.target_moved = false;
        }
        cleanup_plugin_source_best_effort(|| remove_path(&transaction_path));
        progress.transaction_written = false;
        return Err(error);
    }
    cleanup_plugin_source_best_effort(|| remove_path(staging_container));
    Ok(AtomicDirectoryActivation {
        transaction_id: transaction.transaction_id,
        backup_path,
        settled: false,
        target_key: target_key.to_string(),
        target_moved: progress.target_moved,
        target_path: input.target_path.to_string(),
        transaction_path,
    })
}

impl AtomicDirectoryActivation {
    /// Ends the exchange: the backup goes after the authority state names the transaction. A
    /// second call does nothing.
    pub fn finalize(&mut self) {
        if self.settled {
            return;
        }
        self.settled = true;
        if self.target_moved {
            cleanup_plugin_source_best_effort(|| remove_path(&self.backup_path));
        }
        cleanup_plugin_source_best_effort(|| remove_path(&self.transaction_path));
        self.release();
    }

    /// Takes the exchange back, for a later step that failed.
    pub fn rollback(&mut self) -> Result<(), PluginError> {
        if self.settled {
            return Ok(());
        }
        let result = self.restore();
        self.settled = result.is_ok();
        self.release();
        result
    }

    fn restore(&self) -> Result<(), PluginError> {
        remove_path(&self.target_path)?;
        if self.target_moved {
            rename(&self.backup_path, &self.target_path)?;
        }
        cleanup_plugin_source_best_effort(|| remove_path(&self.transaction_path));
        Ok(())
    }

    fn release(&self) {
        let mut active = active_writers();
        active.targets.remove(&self.target_key);
        active.reservations.remove(&self.target_key);
    }
}

/// Writes a file so that a reader sees the old or the new text, never a part.
pub fn write_file_atomically(path: &str, data: &[u8]) -> Result<(), PluginError> {
    let parent = dirname(path);
    let name = basename(path);
    make_directories(&parent)?;
    recover_atomic_target_sync(path)?;
    let temporary_path = join(
        &parent,
        &format!(".{name}.stage-{}", zc_libs::ids::uuid_v4()),
    );
    let (backup_path, transaction_path) = get_atomic_recovery_paths(path);
    let mut target_moved = false;
    let result = exchange_file(path, data, &temporary_path, &backup_path, &mut target_moved);
    cleanup_plugin_source_best_effort(|| remove_file(&temporary_path));
    if result.is_ok() && target_moved {
        cleanup_plugin_source_best_effort(|| remove_file(&backup_path));
    }
    if result.is_ok() || !target_moved {
        cleanup_plugin_source_best_effort(|| remove_file(&transaction_path));
    }
    result
}

fn exchange_file(
    path: &str,
    data: &[u8],
    temporary_path: &str,
    backup_path: &str,
    target_moved: &mut bool,
) -> Result<(), PluginError> {
    fs::write(temporary_path, data)
        .map_err(|error| PluginError::system(&error, "open", temporary_path))?;
    // A rename replaces a file at once and leaves no moment without a target. Where the system
    // refuses it, the way with a backup follows.
    let Err(replace_error) = rename(temporary_path, path) else {
        return Ok(());
    };
    if !path_exists(path) {
        return Err(replace_error);
    }
    // No recovery of another thread may run between the marker and the second rename.
    let _guard = active_writers();
    write_atomic_transaction(
        path,
        temporary_path,
        &AtomicTransaction {
            authority_path: None,
            had_target: true,
            mode: AtomicMode::Standalone,
            transaction_id: zc_libs::ids::uuid_v4(),
        },
    )?;
    rename(path, backup_path)?;
    *target_moved = true;
    if let Err(error) = rename(temporary_path, path) {
        if !path_exists(path) {
            if let Err(rollback_error) = rename(backup_path, path) {
                return Err(append_plugin_source_cleanup_error(
                    error,
                    Some(&rollback_error),
                ));
            }
            *target_moved = false;
        }
        return Err(error);
    }
    Ok(())
}

fn rename(from: &str, to: &str) -> Result<(), PluginError> {
    fs::rename(from, to).map_err(|error| {
        let mut error = PluginError::system(&error, "rename", from);
        error.message = format!("{} -> '{to}'", error.message);
        error
    })
}

/// `rm(path, { force: true })`: a directory is refused.
fn remove_file(path: &str) -> Result<(), PluginError> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(PluginError::system(&error, "rm", path))
        }
        _ => Ok(()),
    }
}

/// `cp(source, target, { force: true, recursive: true })` into a place that does not exist yet.
fn copy_path(source: &str, target: &str) -> Result<(), PluginError> {
    let failed =
        |error: std::io::Error, syscall: &str| PluginError::system(&error, syscall, source);
    let info = fs::symlink_metadata(source).map_err(|error| failed(error, "lstat"))?;
    if info.is_dir() {
        make_directories(target)?;
        for (name, _) in read_directory(source)? {
            copy_path(&join(source, &name), &join(target, &name))?;
        }
        return fs::set_permissions(target, info.permissions())
            .map_err(|error| failed(error, "chmod"));
    }
    if info.is_symlink() {
        let link = fs::read_link(source).map_err(|error| failed(error, "readlink"))?;
        let absolute =
            crate::skills::roots::resolve_path(&dirname(source), &link.display().to_string());
        return symlink(absolute, target).map_err(|error| failed(error, "symlink"));
    }
    if !info.is_file() {
        return Err(PluginError::new(format!(
            "Cannot copy a special file: {source}"
        )));
    }
    fs::copy(source, target)
        .map(drop)
        .map_err(|error| failed(error, "copyfile"))
}

#[cfg(test)]
mod tests {
    use zc_rt::CancelReason;

    use super::*;
    use crate::plugins::helpers::probe::SourcesCase;

    #[test]
    fn an_interrupted_exchange_is_repaired_as_the_original_repairs_it() {
        for case in SourcesCase::all("recover", 31) {
            let target = case.path(case.row["target"].as_str().expect("a target"));
            let result = match recover_atomic_target_sync(&target) {
                Ok(path) => json!({ "value": path }),
                Err(error) => json!({ "error": error.message }),
            };
            case.assert(&case.row["result"], &result);
            case.assert(&case.row["after"], &case.dump());
        }
    }

    #[test]
    fn exchanges_run_as_the_original_runs_them() {
        for mut case in SourcesCase::all("activate", 12) {
            let name = case.name();
            let (source, target) = (case.path("source"), case.path("t"));
            let authority = case.path("authority.json");
            let cancel = CancelToken::new();
            if name == "cancelled" {
                cancel.cancel(CancelReason::User);
            }
            let prepare = |staged: &str| match name.as_str() {
                "prepare" => fs::write(join(staged, "made"), "made")
                    .map_err(|error| PluginError::new(error.to_string())),
                "prepare-fails" => Err(PluginError::new("prepare failed")),
                "cancelled-in-prepare" => {
                    cancel.cancel(CancelReason::User);
                    Ok(())
                }
                _ => Ok(()),
            };
            let input = ActivateDirectoryAtomicallyInput {
                authority_path: (name == "coordinated").then_some(authority.as_str()),
                prepare: Some(&prepare),
                cancel: &cancel,
                source_path: (name != "prepare").then_some(source.as_str()),
                target_path: &target,
            };
            let mut activation = None;
            for step in case.steps() {
                let none = |()| None;
                let result = match step.as_str() {
                    "activate" => activate_directory_atomically(&input).map(|made| {
                        activation = Some(made);
                        None
                    }),
                    "activate-again" => {
                        activate_directory_atomically(&ActivateDirectoryAtomicallyInput {
                            prepare: None,
                            ..input
                        })
                        .map(|mut made| {
                            made.finalize();
                            None
                        })
                    }
                    "replace" => replace_directory_atomically(&input).map(none),
                    "recover" => recover_atomic_target_sync(&target).map(Some),
                    "commit" => {
                        let id = &activation.as_ref().expect("an exchange").transaction_id;
                        let state = json!({ "x": [{ "cacheTransactionId": id }] }).to_string();
                        write_file_atomically(&authority, state.as_bytes()).map(none)
                    }
                    "finalize" => {
                        activation.as_mut().expect("an exchange").finalize();
                        Ok(None)
                    }
                    _ => activation
                        .as_mut()
                        .expect("an exchange")
                        .rollback()
                        .map(none),
                };
                case.assert_step(&result);
            }
        }
    }

    #[test]
    fn files_are_written_as_the_original_writes_them() {
        for mut case in SourcesCase::all("write", 4) {
            let path = case.path(if case.name() == "new" {
                "deep/dir/f.json"
            } else {
                "f.json"
            });
            for step in case.steps() {
                let result = if step == "write" {
                    write_file_atomically(&path, b"one").map(|()| None)
                } else {
                    recover_atomic_target_sync(&path).map(Some)
                };
                case.assert_step(&result);
            }
        }
    }

    /// Readers that repair the target while it is exchanged: each sees a whole generation.
    #[test]
    fn a_reader_never_sees_a_part_of_an_exchange() {
        let root = crate::plugins::helpers::probe::scratch("atomic-readers");
        let path = |name: &str| root.join(name).display().to_string();
        let (source, target) = (path("source"), path("t"));
        for directory in [&source, &target] {
            fs::create_dir_all(directory).expect("a directory");
            fs::write(join(directory, "file"), "whole").expect("a file");
        }
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        recover_atomic_target_sync(&target).expect("a readable generation");
                        std::thread::sleep(std::time::Duration::from_micros(1));
                    }
                });
            }
            let cancel = CancelToken::new();
            let input = ActivateDirectoryAtomicallyInput {
                authority_path: None,
                prepare: None,
                cancel: &cancel,
                source_path: Some(&source),
                target_path: &target,
            };
            let results: Vec<_> = (0..1000)
                .map(|_| replace_directory_atomically(&input))
                .collect();
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            for result in results {
                assert_eq!(result, Ok(()));
            }
        });
        assert_eq!(read_text(&join(&target, "file")).as_deref(), Ok("whole"));
        assert_eq!(read_directory(&path("")).expect("a directory").len(), 2);
    }
}
