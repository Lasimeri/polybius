//! Port of `packages/shared/src/node/privateFilePersistence.ts`: locked updates, private atomic
//! writes and backups of corrupt files.
//!
//! `withFileLock` (the in-process FIFO in front of the inter-process lock) and
//! `atomicWritePrivateTextFile` are implemented once by `zc_libs::fsx` (`with_file_lock`,
//! `atomic_write_private`); this file is the TypeScript entry point over them. Differences:
//! waiting is cancellable, the operation returns a `Result`, and the rename retry delays of a
//! private write are those of `zc_libs::fsx` (retries on `EPERM` / `EBUSY` / `EACCES` only on
//! Windows, where those codes are transient; elsewhere they are real permission errors).

use std::io::{self, Write};
use std::path::Path;

use zc_libs::fsx::{
    DEFAULT_LOCK_MAX_WAIT_MS, DEFAULT_LOCK_OWNERLESS_GRACE_MS, DEFAULT_LOCK_RETRY_DELAYS_MS,
    FileLockOptions,
};
use zc_rt::CancelToken;

use super::atomic_file_lock::fsx_error;
use crate::errors::SharedError;

/// The lock tuning of [`with_file_lock`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharedFileLockOptions {
    /// Pauses between lock attempts (`[25, 50, 100, 200, 400]` by default).
    pub lock_retry_delays_ms: Option<Vec<u64>>,
    /// Age after which an ownerless lock is reclaimed (100 ms by default).
    pub lock_ownerless_grace_ms: Option<u64>,
    /// Total wait (8 s by default).
    pub lock_max_wait_ms: Option<u64>,
}

/// Runs `operation` while holding the lock of `file_path`. Dozens of callers of one process
/// polling the directory lock at once would stampede, and late requests could hit the 8 s
/// timeout after a very short real write; callers of a process queue up first (FIFO), and only
/// the head competes for the OS lock.
pub fn with_file_lock<T>(
    file_path: &str,
    operation: impl FnOnce() -> Result<T, SharedError>,
    options: &SharedFileLockOptions,
    cancel: &CancelToken,
) -> Result<T, SharedError> {
    let lock_options = FileLockOptions {
        retry_delays_ms: options
            .lock_retry_delays_ms
            .clone()
            .unwrap_or_else(|| DEFAULT_LOCK_RETRY_DELAYS_MS.to_vec()),
        ownerless_grace_ms: options
            .lock_ownerless_grace_ms
            .unwrap_or(DEFAULT_LOCK_OWNERLESS_GRACE_MS),
        max_wait_ms: options.lock_max_wait_ms.unwrap_or(DEFAULT_LOCK_MAX_WAIT_MS),
    };
    zc_libs::fsx::with_file_lock(Path::new(file_path), cancel, &lock_options, operation)
        .map_err(fsx_error)?
}

/// Writes `content` atomically with mode `0o600` (a hidden temporary file, then a rename).
pub fn atomic_write_private_text_file(
    file_path: &str,
    content: &str,
    cancel: &CancelToken,
) -> Result<(), SharedError> {
    zc_libs::fsx::atomic_write_private(Path::new(file_path), content.as_bytes(), cancel)
        .map_err(fsx_error)
}

fn io_failure(error: &io::Error) -> SharedError {
    SharedError::message(error.to_string())
}

#[cfg(unix)]
fn create_private_exclusive(path: &str, content: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(content)
}

#[cfg(not(unix))]
fn create_private_exclusive(path: &str, content: &[u8]) -> io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(content)
}

#[cfg(unix)]
fn make_private(path: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn make_private(_path: &str) -> io::Result<()> {
    Ok(())
}

/// Backs up a corrupt file next to it as `<file>.corrupt-<24 hex of its SHA-256>.bak` with mode
/// `0o600` and returns the backup path. The same corrupt credential is read again and again by
/// the desktop, the CLI and retry loops; a content-derived name created exclusively makes the
/// failure path converge on one copy of the evidence, and avoids inheriting loose historical
/// permissions through a copy.
pub fn backup_corrupt_file(file_path: &str) -> Result<String, SharedError> {
    let content = std::fs::read(file_path).map_err(|error| io_failure(&error))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &content);
    let content_id = &zc_libs::codec::hex_encode(digest.as_ref())[..24];
    let backup_path = format!("{file_path}.corrupt-{content_id}.bak");
    if let Err(error) = create_private_exclusive(&backup_path, &content)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(io_failure(&error));
    }
    make_private(&backup_path).map_err(|error| io_failure(&error))?;
    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_write_and_corrupt_backup() {
        let base = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("private-file-persistence-{}", std::process::id()));
        let file = base
            .join("nested")
            .join("cred.json")
            .to_string_lossy()
            .into_owned();
        let cancel = CancelToken::new();
        let written = with_file_lock(
            &file,
            || atomic_write_private_text_file(&file, "{bad", &CancelToken::new()).map(|()| 7),
            &SharedFileLockOptions::default(),
            &cancel,
        )
        .expect("written");
        assert_eq!(written, 7);
        let backup = backup_corrupt_file(&file).expect("backed up");
        assert!(backup.contains(".corrupt-") && backup.ends_with(".bak"));
        assert_eq!(backup_corrupt_file(&file).expect("again"), backup);
        assert_eq!(std::fs::read_to_string(&backup).expect("read"), "{bad");
        std::fs::remove_dir_all(&base).expect("cleaned up");
    }
}
