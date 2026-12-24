//! Port of `packages/shared/src/node/atomicFileLock.ts`: the inter-process file lock of ZCode.
//!
//! The lock protocol (the `<file>.lock` directory with one `owner-<token>.json`, the identity
//! re-check after acquiring, reclaiming locks of exited owners and stale ownerless locks, the
//! single-file locks of older versions, the timeout that never reclaims after the wait limit)
//! is implemented once, byte for byte, by `zc_libs::fsx::FileLock`; this file is the TypeScript
//! entry point over it. Waiting is cancellable. A timeout is a `SharedError::Error` whose
//! message is the TypeScript message (`Timed out after <ms>ms waiting for the ZCode file lock:
//! <lock>`); the error code `ZCODE_FILE_LOCK_TIMEOUT` is
//! `crate::errors::ZCODE_FILE_LOCK_TIMEOUT_ERROR_CODE`.

use std::path::Path;

use zc_libs::fsx::{FileLock, FileLockOptions, FsxError};
use zc_rt::CancelToken;

use crate::errors::SharedError;

/// The held lock; [`FileLockRelease::release`] is the release function `acquireFileLock`
/// returns (dropping it releases as well).
#[derive(Debug)]
pub struct FileLockRelease {
    lock: FileLock,
}

impl FileLockRelease {
    /// Releases the lock: only this writer's owner file is removed, never a later writer's.
    pub fn release(self) {
        self.lock.release();
    }
}

/// Converts a lock error into the crate error.
pub(crate) fn fsx_error(error: FsxError) -> SharedError {
    match error {
        FsxError::Cancelled(reason) => SharedError::Cancelled(reason),
        failure @ (FsxError::Io(_) | FsxError::System { .. } | FsxError::LockTimeout { .. }) => {
            SharedError::message(failure.to_string())
        }
    }
}

/// Takes the lock of `file_path`, retrying with `retry_delays_ms` (the last delay repeats),
/// reclaiming locks whose owner exited or that are ownerless for longer than
/// `ownerless_grace_ms` (capped at half of `max_wait_ms`), for at most `max_wait_ms`.
pub fn acquire_file_lock(
    file_path: &str,
    retry_delays_ms: &[u64],
    ownerless_grace_ms: u64,
    max_wait_ms: u64,
    cancel: &CancelToken,
) -> Result<FileLockRelease, SharedError> {
    let options = FileLockOptions {
        retry_delays_ms: retry_delays_ms.to_vec(),
        ownerless_grace_ms,
        max_wait_ms,
    };
    FileLock::acquire_with(Path::new(file_path), cancel, &options)
        .map(|lock| FileLockRelease { lock })
        .map_err(fsx_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_lock_times_out_other_waiters() {
        let base = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("atomic-file-lock-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("created");
        let file = base.join("state.json").to_string_lossy().into_owned();
        let cancel = CancelToken::new();
        let held = acquire_file_lock(&file, &[10], 100, 1_000, &cancel).expect("acquired");
        let error = acquire_file_lock(&file, &[10], 100, 60, &cancel).expect_err("held");
        assert!(error.to_string().starts_with("Timed out after "));
        held.release();
        acquire_file_lock(&file, &[10], 100, 1_000, &cancel)
            .expect("free again")
            .release();
        std::fs::remove_dir_all(&base).expect("cleaned up");
    }
}
