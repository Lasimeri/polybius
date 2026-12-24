//! Port of `packages/shared/src/sqlite-migrations/backup.ts`: the table-level backup taken
//! before migrations run.
//!
//! Differences from the TypeScript:
//! - The free-space check before writing (`statfs`, then skipping a volume whose free space is
//!   below the size estimate) is not ported: there is no safe free-space API in the dependency
//!   set, and zc-shared may not call libc directly. A volume that runs out of space still fails
//!   with `ENOSPC`, which is handled like the TypeScript (the volume is skipped and remembered
//!   for the skip marker). Requested in lanes/q1/REQUESTS.md (a `zc_libs::fsx` free-space
//!   helper); the size estimate comes back with it.
//! - The fallback volume list is evaluated after the preferred directories, like the async
//!   generator.

use std::collections::HashSet;
use std::io;

use super::backup_volumes::discover_backup_volumes;
use super::contract::{MigrationBackup, MigrationOptions, SqliteConnection, SqliteMigration};
use super::table_snapshot::{TableSnapshot, identifier, insert_snapshot, snapshot_table};
use crate::errors::SharedError;

const BACKUPS_TO_KEEP: usize = 2;

/// The SQLite file inside a backup directory.
pub const BACKUP_DATABASE_FILE: &str = "tables.sqlite";

/// Where the backup went, or whether it was skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MigrationBackupOutcome {
    /// The backup directory.
    pub path: Option<String>,
    /// Whether no volume could take the backup.
    pub skipped: bool,
}

/// An error inside one volume attempt: file system errors may make the volume unavailable,
/// database errors never do.
enum AttemptError {
    Io(io::Error),
    Shared(SharedError),
}

impl From<io::Error> for AttemptError {
    fn from(error: io::Error) -> Self {
        AttemptError::Io(error)
    }
}

impl From<SharedError> for AttemptError {
    fn from(error: SharedError) -> Self {
        AttemptError::Shared(error)
    }
}

fn io_failure(error: &io::Error) -> SharedError {
    SharedError::message(error.to_string())
}

/// `path.join(directory, name)` for POSIX paths: an empty part is skipped, `.` and `..` are folded,
/// a trailing separator stays, `.` when nothing is left.
fn join(directory: &str, name: &str) -> String {
    let joined = match (directory, name) {
        ("", only) | (only, "") => only.to_owned(),
        _ => format!("{directory}/{name}"),
    };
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
        (true, true) => "/".to_owned(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

fn wall_now() -> i64 {
    use zc_rt::Clock;
    zc_rt::SystemClock::new().wall_ms()
}

#[cfg(unix)]
fn make_directory(path: &str, recursive: bool) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(recursive)
        .mode(0o700)
        .create(path)
}

#[cfg(not(unix))]
fn make_directory(path: &str, recursive: bool) -> io::Result<()> {
    std::fs::DirBuilder::new().recursive(recursive).create(path)
}

#[cfg(unix)]
fn write_private_file(path: &str, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private_file(path: &str, text: &str) -> io::Result<()> {
    std::fs::write(path, text)
}

fn metadata_text(metadata: &MigrationBackup) -> String {
    let value = serde_json::to_value(metadata)
        .expect("backup metadata holds only strings and numbers and always serializes");
    zc_json::stringify::to_string_pretty(&value, 2)
}

/// Backs up every table the pending migrations touch into the first usable volume.
pub fn create_migration_backup(
    db: &dyn SqliteConnection,
    migrations: &[SqliteMigration],
    options: &MigrationOptions,
) -> Result<MigrationBackupOutcome, SharedError> {
    let mut names: Vec<&str> = Vec::new();
    for table in migrations
        .iter()
        .flat_map(|migration| &migration.touched_tables)
    {
        if !names.contains(&table.as_str()) {
            names.push(table);
        }
    }
    let tables = names
        .iter()
        .map(|name| snapshot_table(db, name, None))
        .collect::<Result<Vec<_>, _>>()?;
    // A new database has no history to protect; no empty backup for every in-memory test or
    // first install.
    if tables.iter().all(|table| table.columns.is_empty()) {
        return Ok(MigrationBackupOutcome::default());
    }
    let mut metadata = MigrationBackup {
        version: 1,
        database: options.database.clone(),
        journal_table: options.journal_table,
        migrations: migrations
            .iter()
            .map(|migration| migration.id.clone())
            .collect(),
        tables: tables.iter().map(TableSnapshot::metadata).collect(),
        skipped: None,
    };
    let quoted = identifier(&options.database)?;
    let prefix = format!("{}-", &quoted[1..quoted.len() - 1]);
    let now = || options.now.as_ref().map_or_else(wall_now, |now| now());
    let mut skipped_path: Option<String> = None;
    for directory in candidate_directories(options) {
        let mut created: Option<String> = None;
        let attempt = (|| -> Result<String, AttemptError> {
            make_directory(&directory, true)?;
            let path = join(
                &directory,
                &format!("{prefix}{}-{}", now(), zc_libs::ids::uuid_v4()),
            );
            make_directory(&path, false)?;
            created = Some(path.clone());
            {
                let backup = db.open(&join(&path, BACKUP_DATABASE_FILE), false)?;
                backup.exec("begin")?;
                for table in &tables {
                    if table.columns.is_empty() {
                        continue;
                    }
                    let columns = table
                        .columns
                        .iter()
                        .map(|column| identifier(column))
                        .collect::<Result<Vec<_>, _>>()?;
                    backup.exec(&format!(
                        "create table {} ({})",
                        identifier(&table.name)?,
                        columns.join(",")
                    ))?;
                    insert_snapshot(backup.as_ref(), table)?;
                }
                backup.exec("commit")?;
            }
            write_private_file(&join(&path, "backup.json"), &metadata_text(&metadata))?;
            prune_backups(&directory, &prefix, &path)?;
            Ok(path)
        })();
        match attempt {
            Ok(path) => {
                return Ok(MigrationBackupOutcome {
                    path: Some(path),
                    skipped: false,
                });
            }
            Err(error) => {
                if let Some(path) = created {
                    // Best-effort cleanup of the half-written attempt (`rm -rf`, errors
                    // ignored).
                    let _ = std::fs::remove_dir_all(path);
                }
                match error {
                    AttemptError::Io(error) if is_unavailable_volume(&error) => {
                        skipped_path.get_or_insert(directory);
                    }
                    AttemptError::Io(error) => return Err(io_failure(&error)),
                    AttemptError::Shared(error) => return Err(error),
                }
            }
        }
    }
    metadata.skipped = Some(super::contract::MigrationBackupSkipped::Value);
    // No space is not a failed data migration; the explicit result stays so the startup entry
    // can tell the user, and is never silently dropped.
    if let Some(skipped_path) = skipped_path {
        let path = join(
            &skipped_path,
            &format!("{prefix}{}-{}", now(), zc_libs::ids::uuid_v4()),
        );
        let written = make_directory(&path, true).and_then(|()| {
            write_private_file(&join(&path, "backup.json"), &metadata_text(&metadata))
        });
        if let Err(error) = written
            && !is_unavailable_volume(&error)
        {
            return Err(io_failure(&error));
        }
    }
    if let Some(on_backup_skipped) = &options.on_backup_skipped {
        on_backup_skipped(&metadata);
    }
    Ok(MigrationBackupOutcome {
        path: None,
        skipped: true,
    })
}

fn is_unavailable_volume(error: &io::Error) -> bool {
    zc_libs::fsx::io_error_code(error).is_some_and(|code| {
        ["ENOSPC", "EACCES", "EPERM", "EROFS", "EEXIST", "ENOTDIR"].contains(&code)
    })
}

fn prune_backups(directory: &str, prefix: &str, current: &str) -> io::Result<()> {
    let mut names: Vec<String> = std::fs::read_dir(directory)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(prefix))
        .collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names.reverse();
    let mut kept = 1;
    for name in names {
        let path = join(directory, &name);
        if path == current {
            continue;
        }
        // Only directories this module made, with finished metadata, are consumed; user files
        // and half-written attempts are never cleaned.
        if std::fs::read_to_string(join(&path, "backup.json")).is_err() {
            continue;
        }
        let keep = kept < BACKUPS_TO_KEEP;
        kept += 1;
        if keep {
            continue;
        }
        if let Err(error) = std::fs::remove_dir_all(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    Ok(())
}

fn candidate_directories(options: &MigrationOptions) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut directories: Vec<String> = Vec::new();
    for directory in &options.backup_directories {
        seen.insert(directory.clone());
        directories.push(directory.clone());
    }
    let fallback = match &options.fallback_backup_directories {
        Some(fallback) => fallback(),
        None => discover_backup_volumes(),
    };
    for directory in fallback {
        if seen.insert(directory.clone()) {
            directories.push(directory);
        }
    }
    directories
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Node's answers for `join` of two parts (lanes/t23/path_join_probe.out).
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in include_str!("../../../../lanes/t23/path_join_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.len() != 2 {
                continue;
            }
            rows += 1;
            let part = |index: usize| args[index].as_str().expect("a text");
            let answer = join(part(0), part(1));
            if row["out"] != answer.as_str() {
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!(rows, 1225);
        assert!(wrong.is_empty(), "{} wrong: {}", wrong.len(), wrong[0]);
    }

    #[test]
    fn candidates_keep_order_and_drop_duplicates() {
        let options = MigrationOptions {
            backup_directories: vec!["/a".to_owned(), "/b".to_owned()],
            fallback_backup_directories: Some(Box::new(|| {
                vec!["/b".to_owned(), "/c".to_owned(), "/c".to_owned()]
            })),
            ..MigrationOptions::default()
        };
        assert_eq!(
            candidate_directories(&options),
            vec!["/a".to_owned(), "/b".to_owned(), "/c".to_owned()]
        );
    }

    #[test]
    fn unavailable_volume_codes() {
        assert!(is_unavailable_volume(&io::Error::from_raw_os_error(
            libc::ENOSPC
        )));
        assert!(is_unavailable_volume(&io::Error::from_raw_os_error(
            libc::ENOTDIR
        )));
        assert!(!is_unavailable_volume(&io::Error::from_raw_os_error(
            libc::ENOENT
        )));
        assert!(!is_unavailable_volume(&io::Error::other("plain")));
    }
}
