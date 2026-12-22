//! Port of `packages/services/src/data-root/migration.ts` (358 lines): finding old data roots and
//! copying them into a new one.
//!
//! A migration runs only after a user's decision or under the explicit action `migrate`. It
//! copies and never moves: the old root stays. The copy goes into a staging directory on the
//! same volume and arrives with one rename.
//!
//! Deviations (ruling R-ROOT-5, lanes/t23/STATUS.md):
//! - [`LEGACY_DATA_ROOT_DIR_NAMES`], the old root names looked for under a base directory, is
//!   EMPTY: this program never reads, copies or moves a directory of the original. So
//!   [`discover_legacy_data_root_candidates`] finds nothing; the code behind it takes the names
//!   as a parameter.
//! - A target root without a marker file is adopted, not backed up out of the way: the marker is
//!   written in place and the staged copy is dropped, as for a root that is already legitimate.
//!
//! Other differences: everything blocks, so the cleanup of stale staging directories ends before
//! [`cleanup_stale_migration_staging`] returns (the original does not wait for it).

use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zc_json::date::to_iso;
use zc_shared::data_root::{
    DATA_ROOT_MANIFEST_FILE_NAME, DATA_ROOT_MANIFEST_SCHEMA_VERSION, DATA_ROOT_PRODUCT_ID,
    DataRootManifest, DataRootManifestCreatedBy, DataRootManifestMigration,
    DataRootManifestMigrationMode, ZCODE_DATA_ROOT_DIR_NAME,
};

use super::ownership::{
    forfeit_conflicting_data_root, join, now_ms, read_data_root_status,
    read_legacy_data_base_dir_from_settings, resolve_data_root_dir, write_data_root_manifest,
    write_data_root_manifest_into_root,
};
use super::types::{
    DataRootMigrated, DataRootMigrationFailure, DataRootMigrationPhase, DataRootMigrationProgress,
    DataRootMigrationResult, DataRootStatus, LegacyDataRootCandidate, LegacyDataRootCandidateStats,
};
use crate::logger::service_logger::{ServiceLoggerOptions, create_service_logger};

/// A staging directory older than this was left by a killed process and may be cleaned up.
const STAGING_STALE: Duration = Duration::from_secs(60 * 60);

/// The names of old data roots looked for under a base directory (see the module text).
pub const LEGACY_DATA_ROOT_DIR_NAMES: &[&str] = &[];

enum CopyError {
    Cancelled,
    Io(io::Error),
}

impl From<io::Error> for CopyError {
    fn from(error: io::Error) -> CopyError {
        CopyError::Io(error)
    }
}

fn resolve(path: &str) -> String {
    let mut resolved = std::path::PathBuf::new();
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.into());
    for part in absolute.components() {
        match part {
            std::path::Component::ParentDir => {
                resolved.pop();
            }
            part => resolved.push(part),
        }
    }
    resolved.display().to_string()
}

fn expand_home_dir(value: &str) -> String {
    zc_libs::fsx::expand_tilde(value).display().to_string()
}

/// `discoverLegacyDataRootCandidates(baseDir)`: the old root of this base, then the one of the
/// custom base its settings file names (one level, not recursive).
pub fn discover_legacy_data_root_candidates(base_dir: &str) -> Vec<LegacyDataRootCandidate> {
    discover_candidates_named(base_dir, LEGACY_DATA_ROOT_DIR_NAMES)
}

pub(super) fn discover_candidates_named(
    base_dir: &str,
    legacy_names: &[&str],
) -> Vec<LegacyDataRootCandidate> {
    let mut candidates: Vec<LegacyDataRootCandidate> = Vec::new();
    for name in legacy_names {
        let mut add = |base_dir: String, is_primary_base: bool| {
            let legacy_root = join(&base_dir, name);
            let seen = candidates
                .iter()
                .any(|found| resolve(&found.legacy_root) == resolve(&legacy_root));
            if !seen && Path::new(&legacy_root).exists() {
                candidates.push(LegacyDataRootCandidate {
                    base_dir,
                    legacy_root,
                    is_primary_base,
                });
            }
        };
        add(base_dir.to_string(), true);
        // A custom data directory of the old settings is the user's data as well.
        if let Some(configured) = read_legacy_data_base_dir_from_settings(&join(base_dir, name)) {
            add(resolve(&expand_home_dir(&configured)), false);
        }
    }
    candidates
}

fn mtime_ms(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// `collectLegacyCandidateStats(legacyRoot)`: size, number of entries and last change; an entry
/// that cannot be read counts as nothing.
pub fn collect_legacy_candidate_stats(legacy_root: &str) -> LegacyDataRootCandidateStats {
    fn walk(directory: &Path, stats: &mut (u64, u64, i64)) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            stats.1 += 1;
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                walk(&entry.path(), stats);
            } else if file_type.is_file()
                && let Ok(metadata) = entry.metadata()
            {
                stats.0 += metadata.len();
                stats.2 = stats.2.max(mtime_ms(&metadata));
            }
        }
    }
    let mut stats = (0, 0, 0);
    walk(Path::new(legacy_root), &mut stats);
    if let Ok(metadata) = std::fs::metadata(legacy_root) {
        stats.2 = stats.2.max(mtime_ms(&metadata));
    }
    LegacyDataRootCandidateStats {
        size_bytes: stats.0,
        item_count: stats.1,
        modified_at: (stats.2 > 0).then(|| to_iso(stats.2)),
    }
}

fn copy_tree(
    source: &Path,
    destination: &Path,
    is_cancelled: &dyn Fn() -> bool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), CopyError> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        if is_cancelled() {
            return Err(CopyError::Cancelled);
        }
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let file_type = entry.file_type()?;
        // A symbolic link is skipped (a Windows process without the right cannot create one).
        if file_type.is_dir() {
            copy_tree(&from, &to, is_cancelled, on_bytes)?;
            inherit_source_mode(&from, &to);
        } else if file_type.is_file()
            && !should_skip_transient_file(&entry.file_name().to_string_lossy())
        {
            let size = entry.metadata().map_or(0, |metadata| metadata.len());
            std::fs::copy(&from, &to)?;
            inherit_source_mode(&from, &to);
            on_bytes(size);
        }
    }
    Ok(())
}

/// `inheritSourceMode`: a private file (0600, credentials) must not become readable to others by
/// the copy. A mode that cannot be set does not stop the migration.
fn inherit_source_mode(source: &Path, destination: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(source) {
            let mode = metadata.permissions().mode() & 0o777;
            let _ = std::fs::set_permissions(destination, std::fs::Permissions::from_mode(mode));
        }
    }
    #[cfg(not(unix))]
    let _ = (source, destination);
}

/// The atomic write of `setting.json` creates `setting.json.<x>.tmp` and `.lock` for a moment;
/// they may be gone when the copy reaches them.
fn should_skip_transient_file(name: &str) -> bool {
    name == ".DS_Store" || name.ends_with(".lock") || name.starts_with("setting.json.")
}

fn staging_prefix() -> String {
    format!("{ZCODE_DATA_ROOT_DIR_NAME}.migrating-")
}

/// `cleanupStaleMigrationStaging(baseDir)`: removes this program's staging directories that a
/// killed migration left under the base (older than an hour). A failure stops nothing.
pub fn cleanup_stale_migration_staging(base_dir: &str) {
    let Ok(entries) = std::fs::read_dir(base_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let is_staging = entry.file_type().is_ok_and(|file_type| file_type.is_dir())
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with(&staging_prefix());
        let is_stale = || {
            let modified = entry.metadata().and_then(|metadata| metadata.modified());
            modified
                .ok()
                .and_then(|time| SystemTime::now().duration_since(time).ok())
                .is_some_and(|age| age >= STAGING_STALE)
        };
        if is_staging && is_stale() && std::fs::remove_dir_all(entry.path()).is_ok() {
            create_service_logger("data-root-migration", ServiceLoggerOptions::default()).info(
                None,
                &["清理残留迁移目录", &entry.path().display().to_string()],
            );
        }
    }
}

/// `ExecuteDataRootCopyMigrationInput`.
pub struct ExecuteDataRootCopyMigrationInput<'a> {
    /// `candidates`.
    pub candidates: &'a [LegacyDataRootCandidate],
    /// `createdBy`.
    pub created_by: DataRootManifestCreatedBy,
    /// `appVersion`.
    pub app_version: &'a str,
    /// `mode`: the mode the marker records.
    pub mode: DataRootManifestMigrationMode,
    /// `onProgress`.
    pub on_progress: Option<&'a dyn Fn(&DataRootMigrationProgress)>,
    /// `isCancelled`.
    pub is_cancelled: Option<&'a dyn Fn() -> bool>,
}

fn remove_tree(path: &str) -> io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// `executeDataRootCopyMigration(input)`: per candidate the staged copy, the marker, the backup
/// of a conflicting root and the rename. A cancel can only happen while copying, when the target
/// has not been touched.
pub fn execute_data_root_copy_migration(
    input: &ExecuteDataRootCopyMigrationInput<'_>,
) -> DataRootMigrationResult {
    if input.candidates.is_empty() {
        return Err(DataRootMigrationFailure {
            error: "没有可迁移的旧数据目录".to_string(),
            cancelled: false,
        });
    }
    let mut staging_paths = Vec::new();
    migrate_candidates(input, &mut staging_paths).map_err(|error| {
        for staging in &staging_paths {
            // What cannot be removed is left to the cleanup of the next start.
            let _ = remove_tree(staging);
        }
        match error {
            CopyError::Cancelled => DataRootMigrationFailure {
                error: "迁移已取消".to_string(),
                cancelled: true,
            },
            CopyError::Io(error) => {
                let error = error.to_string();
                create_service_logger("data-root-migration", ServiceLoggerOptions::default())
                    .error(None, &["数据根迁移失败:", &error]);
                DataRootMigrationFailure {
                    error,
                    cancelled: false,
                }
            }
        }
    })
}

fn migrate_candidates(
    input: &ExecuteDataRootCopyMigrationInput<'_>,
    staging_paths: &mut Vec<String>,
) -> Result<DataRootMigrated, CopyError> {
    let is_cancelled = || {
        input
            .is_cancelled
            .is_some_and(|is_cancelled| is_cancelled())
    };
    let total_bytes: u64 = input
        .candidates
        .iter()
        .map(|candidate| collect_legacy_candidate_stats(&candidate.legacy_root).size_bytes)
        .sum();
    let mut copied_bytes = 0;
    let mut migrated = DataRootMigrated::default();
    for candidate in input.candidates {
        if is_cancelled() {
            return Err(CopyError::Cancelled);
        }
        let base_dir = candidate.base_dir.as_str();
        let report = |phase: DataRootMigrationPhase, copied_bytes: u64| {
            if let Some(on_progress) = input.on_progress {
                on_progress(&DataRootMigrationProgress {
                    phase,
                    copied_bytes,
                    total_bytes: Some(total_bytes),
                    current_base_dir: Some(base_dir.to_string()),
                });
            }
        };
        let target_root = resolve_data_root_dir(base_dir);
        let staging_root = join(
            base_dir,
            &format!("{}{}", staging_prefix(), zc_libs::ids::uuid_v4()),
        );
        staging_paths.push(staging_root.clone());
        report(DataRootMigrationPhase::Preparing, copied_bytes);

        remove_tree(&staging_root)?;
        copy_tree(
            Path::new(&candidate.legacy_root),
            Path::new(&staging_root),
            &is_cancelled,
            &mut |bytes| {
                copied_bytes += bytes;
                report(DataRootMigrationPhase::Copying, copied_bytes);
            },
        )?;

        let now = to_iso(now_ms());
        let manifest = DataRootManifest {
            product: DATA_ROOT_PRODUCT_ID.to_string(),
            schema_version: DATA_ROOT_MANIFEST_SCHEMA_VERSION,
            created_by: input.created_by,
            created_at: now.clone(),
            first_seen_version: input.app_version.to_string(),
            migration: Some(DataRootManifestMigration {
                from: candidate.legacy_root.clone(),
                at: now,
                mode: input.mode,
            }),
        };
        write_data_root_manifest_into_root(&staging_root, &manifest)?;
        report(DataRootMigrationPhase::Finalizing, copied_bytes);

        // Another product's or a corrupt root is backed up first; a legitimate one was finished
        // by a concurrent process.
        let status = read_data_root_status(base_dir);
        if status.is_unmarked() {
            // Deviation: adopted, not moved.
            write_data_root_manifest(
                base_dir,
                &DataRootManifest {
                    migration: None,
                    ..manifest
                },
            )?;
            remove_tree(&staging_root)?;
            continue;
        }
        match &status {
            DataRootStatus::Normal { .. } => {
                remove_tree(&staging_root)?;
                continue;
            }
            DataRootStatus::Unowned { .. } | DataRootStatus::Corrupt { .. } => {
                forfeit_conflicting_data_root(base_dir, &status)?;
            }
            DataRootStatus::Absent => {}
        }
        if let Err(error) = std::fs::rename(&staging_root, &target_root) {
            // A concurrent process may have just finished: its result is taken.
            if !matches!(
                read_data_root_status(base_dir),
                DataRootStatus::Normal { .. }
            ) {
                return Err(error.into());
            }
            remove_tree(&staging_root)?;
            continue;
        }
        migrated
            .manifest_paths
            .push(join(&target_root, DATA_ROOT_MANIFEST_FILE_NAME));
        migrated.migrated_bases.push(target_root);
    }
    Ok(migrated)
}
