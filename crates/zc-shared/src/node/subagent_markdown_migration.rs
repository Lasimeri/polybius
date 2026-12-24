//! Port of `packages/shared/src/node/subagentMarkdownMigration.ts`: the atomic in-place
//! migration of subagent files (markdown provider selections and the state JSON).
//!
//! Blocking instead of `async`; the lock is `with_file_lock` of `private_file_persistence.rs`.
//! File identity checks use the device / inode / mode of the Unix metadata.

use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use serde_json::Value;
use zc_rt::CancelToken;

use super::private_file_persistence::{SharedFileLockOptions, with_file_lock};
use crate::errors::SharedError;
use crate::subagent_markdown_selection::migrate_subagent_markdown_provider;
use crate::subagent_state_migration::import_subagent_state_selections;

/// One file that could not be migrated.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentMarkdownMigrationFailure {
    /// The file or directory.
    pub path: String,
    /// What went wrong.
    pub error: SharedError,
}

/// The outcome of [`migrate_user_subagent_markdown`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SubagentMarkdownMigrationResult {
    /// The files rewritten.
    pub migrated: Vec<String>,
    /// The files that failed.
    pub failures: Vec<SubagentMarkdownMigrationFailure>,
}

/// Why a file migration stopped.
enum MigrateError {
    /// The content is not JSON (`SyntaxError`).
    Syntax,
    /// A file system error.
    Io(io::Error),
    /// Any other error.
    Other(SharedError),
}

impl From<io::Error> for MigrateError {
    fn from(error: io::Error) -> Self {
        MigrateError::Io(error)
    }
}

impl MigrateError {
    fn into_shared(self) -> SharedError {
        match self {
            MigrateError::Syntax => SharedError::Error {
                name: "SyntaxError".to_owned(),
                message: "Unexpected token in JSON".to_owned(),
            },
            MigrateError::Io(error) => SharedError::message(error.to_string()),
            MigrateError::Other(error) => error,
        }
    }
}

/// The shared atomic import boundary: the old fields of the JSON are interpreted only here;
/// after it is written, readers only read the current fields.
pub fn migrate_subagent_state_file(path: &str, cancel: &CancelToken) -> Result<(), SharedError> {
    let outcome = migrate_file(path, cancel, |original| {
        let parsed: Value = serde_json::from_str(original).map_err(|_| MigrateError::Syntax)?;
        let Some(object) = parsed.as_object() else {
            return Ok(original.to_owned());
        };
        let next = Value::Object(import_subagent_state_selections(object));
        Ok(
            if zc_json::stringify::to_string(&next) == zc_json::stringify::to_string(&parsed) {
                original.to_owned()
            } else {
                zc_json::stringify::to_string_pretty(&next, 2)
            },
        )
    });
    match outcome {
        Ok(_) => Ok(()),
        // A corrupt file keeps the existing empty-override meaning and the original is not
        // overwritten; an I/O error does not pose as a successful migration.
        Err(MigrateError::Syntax) => Ok(()),
        Err(MigrateError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into_shared()),
    }
}

fn migrate_file(
    path: &str,
    cancel: &CancelToken,
    transform: impl FnOnce(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    let info = std::fs::symlink_metadata(path)?;
    if !info.is_file() {
        return Ok(false);
    }
    let mut inner: Option<MigrateError> = None;
    let outcome = with_file_lock(
        path,
        || match migrate_locked(path, transform) {
            Ok(changed) => Ok(changed),
            Err(error) => {
                inner = Some(error);
                Ok(false)
            }
        },
        &SharedFileLockOptions::default(),
        cancel,
    )
    .map_err(MigrateError::Other)?;
    match inner {
        Some(error) => Err(error),
        None => Ok(outcome),
    }
}

fn migrate_locked(
    path: &str,
    transform: impl FnOnce(&str) -> Result<String, MigrateError>,
) -> Result<bool, MigrateError> {
    let before = std::fs::symlink_metadata(path)?;
    if !before.is_file() || before.mode() & 0o222 == 0 {
        return Ok(false);
    }
    let original = std::fs::read_to_string(path)?;
    let next = transform(&original)?;
    if next == original {
        return Ok(false);
    }
    let file = Path::new(path);
    let directory = file.parent().unwrap_or_else(|| Path::new("."));
    let physical_directory = std::fs::canonicalize(directory)?;
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = directory.join(format!(".{name}.{}.tmp", zc_libs::ids::uuid_v4()));
    let result = (|| -> Result<bool, MigrateError> {
        let mode = before.mode() & 0o777;
        let mut handle = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temp)?;
        io::Write::write_all(&mut handle, next.as_bytes())?;
        drop(handle);
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(mode))?;
        // External editors hold no application lock: the original text and the file identity
        // are compared before writing, so a concurrent change is never overwritten.
        let current = std::fs::symlink_metadata(path)?;
        if !current.is_file()
            || current.ino() != before.ino()
            || current.dev() != before.dev()
            || std::fs::canonicalize(directory)? != physical_directory
            || std::fs::read_to_string(path)? != original
        {
            return Err(MigrateError::Other(SharedError::message(
                "Subagent file changed during migration",
            )));
        }
        std::fs::rename(&temp, path)?;
        Ok(true)
    })();
    if let Err(error) = std::fs::remove_file(&temp)
        && error.kind() != io::ErrorKind::NotFound
        && result.is_ok()
    {
        return Err(error.into());
    }
    result
}

fn is_markdown_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

/// Callers pass only the user agents root of their own environment; project and plugin
/// directories must never reach this automatic write entry.
pub fn migrate_user_subagent_markdown(
    user_root: &str,
    cancel: &CancelToken,
) -> SubagentMarkdownMigrationResult {
    let mut result = SubagentMarkdownMigrationResult::default();
    visit(user_root, cancel, &mut result);
    result
}

fn visit(directory: &str, cancel: &CancelToken, result: &mut SubagentMarkdownMigrationResult) {
    let listing = (|| -> io::Result<Vec<(String, std::fs::FileType)>> {
        // Links inside the user directory must not lead writes into projects, plugins or other
        // directories.
        let root = std::fs::symlink_metadata(directory)?;
        if !root.is_dir() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            entries.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.file_type()?,
            ));
        }
        // node's readdir gives the names sorted by their bytes.
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(entries)
    })();
    let entries = match listing {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                result.failures.push(SubagentMarkdownMigrationFailure {
                    path: directory.to_owned(),
                    error: SharedError::message(error.to_string()),
                });
            }
            return;
        }
    };
    for (name, kind) in entries {
        let path = Path::new(directory)
            .join(&name)
            .to_string_lossy()
            .into_owned();
        if kind.is_dir() {
            visit(&path, cancel, result);
        } else if kind.is_file() && is_markdown_name(&name) {
            match migrate_file(&path, cancel, |content| {
                Ok(migrate_subagent_markdown_provider(content))
            }) {
                Ok(true) => result.migrated.push(path),
                Ok(false) => {}
                Err(error) => result.failures.push(SubagentMarkdownMigrationFailure {
                    path,
                    error: error.into_shared(),
                }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "---\nname: helper\ndescription: test\nmodel: builtin:bigmodel-coding-plan/GLM\nthoughtLevel: high\n---\n正文\n";

    fn fixture(name: &str) -> std::path::PathBuf {
        let root = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("subagent-migration-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("group")).expect("created");
        root
    }

    // From test/subagentMarkdownMigration.test.ts (the rename / write fault injections need a
    // mocked file system and are not ported).
    #[test]
    fn migrates_markdown_files_below_the_user_root() {
        let root = fixture("markdown");
        let file = root.join("group").join("helper.md");
        std::fs::write(&file, OLD).expect("written");
        std::fs::write(root.join("notes.txt"), OLD).expect("written");
        let cancel = CancelToken::new();
        let result = migrate_user_subagent_markdown(&root.to_string_lossy(), &cancel);
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        assert_eq!(result.migrated, [file.to_string_lossy().into_owned()]);
        let migrated = std::fs::read_to_string(&file).expect("read");
        assert_eq!(migrated, migrate_subagent_markdown_provider(OLD));
        assert_eq!(
            std::fs::read_to_string(root.join("notes.txt")).expect("read"),
            OLD
        );
        let again = migrate_user_subagent_markdown(&root.to_string_lossy(), &cancel);
        assert!(again.migrated.is_empty());
        let missing = migrate_user_subagent_markdown("/nonexistent-zcode-agents", &cancel);
        assert!(missing.failures.is_empty() && missing.migrated.is_empty());
        std::fs::remove_dir_all(&root).expect("cleaned up");
    }

    /// The row of site `markdown` of lanes/t23/listing_order_probe.out: the files are migrated in
    /// the order of node's sorted listing.
    #[test]
    fn the_order_of_a_listing_equals_the_original() {
        let row = include_str!("../../../../lanes/t23/listing_order_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("a row"))
            .find(|row| row["site"] == "markdown")
            .expect("the row");
        let root = fixture("order");
        for file in row["files"].as_array().expect("files") {
            let path = root.join(file[0].as_str().expect("a path"));
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("created");
            std::fs::write(path, file[1].as_str().expect("a text")).expect("written");
        }
        let agents = root.join("agents");
        let result = migrate_user_subagent_markdown(&agents.to_string_lossy(), &CancelToken::new());
        let answer = serde_json::json!({
            "migrated": result.migrated, "failures": result.failures.len(),
        });
        assert_eq!(
            answer
                .to_string()
                .replace(&*root.to_string_lossy(), "SCRATCH"),
            row["out"].to_string()
        );
        std::fs::remove_dir_all(&root).expect("cleaned up");
    }

    #[test]
    fn state_files_ignore_corrupt_and_missing_files() {
        let root = fixture("state");
        let cancel = CancelToken::new();
        let corrupt = root.join("state.json");
        std::fs::write(&corrupt, "{not json").expect("written");
        migrate_subagent_state_file(&corrupt.to_string_lossy(), &cancel).expect("ignored");
        assert_eq!(
            std::fs::read_to_string(&corrupt).expect("read"),
            "{not json"
        );
        migrate_subagent_state_file(&root.join("missing.json").to_string_lossy(), &cancel)
            .expect("missing is fine");
        std::fs::remove_dir_all(&root).expect("cleaned up");
    }
}
