//! Port of `packages/services/src/storage/app/ports.ts` (51 lines): the ports of the storage
//! service. It depends on these alone; adapters do the work on the disk and are handed in.
//!
//! WHAT THE PORTS DO TO A USER'S FILES: [`FsCleanerPort::delete_files`] REMOVES FILES OF A USER
//! below a root. The other four methods read: the roots, the sizes of a scan, the volume of a path,
//! the files that a cleaning could take. This file itself touches nothing.
//!
//! THE PORT'S CONDITIONS FOR ITS OWN ADAPTER, which this file cannot enforce. They are NOT READ
//! FROM THE ORIGINAL'S ADAPTER, which was not opened:
//! - THE TARGETS OF `delete_files` COME FROM
//!   [`plan_storage_clean`](crate::storage::domain::clean_plan::plan_storage_clean) ALONE.
//! - EACH PATH IS JUDGED PLAIN AGAIN BEFORE IT IS JOINED TO THE ROOT.
//! - ONE FILE OR ONE LINK AT A TIME, NEVER THROUGH A LINK, NEVER RECURSIVELY.
//!
//! A REMOVAL THAT WAS BEGUN RUNS TO ITS END AND ANSWERS WHAT IT REMOVED: `delete_files` takes no
//! cancel token, as in the original, whose answer has no member that says it was stopped.
//!
//! Differences:
//! - The signal of a scan's request is the parameter `cancel` of [`ScanRunnerPort::run`]. The
//!   original refuses a stopped scan with an error named AbortError; here it is
//!   [`SharedError::Cancelled`].
//! - RECORDED DEVIATION: [`FsCleanerPort::list_candidates`] takes a cancel token, which the original
//!   has not: it walks a whole root and changes nothing. `resolve_roots` and `probe` take none.
//! - `on_progress` is lent for the length of the call. It is called with no lock held.
//! - Name added for a type the original writes in place: [`StorageDeleteOptions`].
//!
//! No Debug: [`StorageScanProgress`], [`StorageScanRunRequest`], [`StorageDeleteResult`] and
//! [`StorageDeleteOptions`] hold the paths of a user's files.
//!
//! Types only, proven by the files that use them.

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::storage::{StoragePathError, StorageRootSpec, StorageRootUsage, StorageVolume};

use crate::storage::domain::clean_plan::StorageCleanCandidate;
use crate::storage::domain::storage_catalog::StorageCleanScope;

/// Says which roots there are.
pub trait RootsResolverPort: Send + Sync {
    /// The roots of the program's data.
    fn resolve_roots(&self) -> Result<Vec<StorageRootSpec>, SharedError>;
}

/// What a scan has found so far, or in the end.
#[derive(Clone, PartialEq)]
pub struct StorageScanProgress {
    pub roots: Vec<StorageRootUsage>,
    pub errors: Vec<StoragePathError>,
}

/// What a scan is asked.
pub struct StorageScanRunRequest<'a> {
    pub roots: Vec<StorageRootSpec>,
    /// The runner reports at its own pace; the job of the app layer sees to the throttling.
    pub on_progress: &'a (dyn Fn(StorageScanProgress) + Send + Sync),
}

/// Runs a scan.
pub trait ScanRunnerPort: Send + Sync {
    /// Walks the roots and adds up their sizes. A scan that is stopped answers
    /// [`SharedError::Cancelled`].
    fn run(
        &self,
        request: StorageScanRunRequest<'_>,
        cancel: &CancelToken,
    ) -> Result<StorageScanProgress, SharedError>;
}

/// Asks for the volume of a path.
pub trait VolumeProbePort: Send + Sync {
    /// The volume that `path` lies on, `None` when it cannot be told.
    fn probe(&self, path: &str) -> Result<Option<StorageVolume>, SharedError>;
}

/// What a removal did.
#[derive(Clone, PartialEq)]
pub struct StorageDeleteResult {
    pub deleted_count: u64,
    pub freed_bytes: u64,
    /// The paths that could not be removed.
    pub failures: Vec<StoragePathError>,
}

/// How a removal is done.
#[derive(Clone, PartialEq, Eq)]
pub struct StorageDeleteOptions {
    /// Directories to leave in place. A GUESS FROM THE NAME: the original's adapter seems to remove
    /// other directories that became empty. Whoever ports it settles that from its lines.
    pub keep_directories: Vec<String>,
}

/// Finds and removes the files of a cleaning.
pub trait FsCleanerPort: Send + Sync {
    /// The files below `root_path` that lie in `scopes`.
    fn list_candidates(
        &self,
        root_path: &str,
        scopes: &[StorageCleanScope],
        cancel: &CancelToken,
    ) -> Result<Vec<StorageCleanCandidate>, SharedError>;

    /// REMOVES `targets` BELOW `root_path`, to the end once it has begun. The header of this file
    /// names the conditions that an implementation keeps.
    fn delete_files(
        &self,
        root_path: &str,
        targets: &[StorageCleanCandidate],
        options: &StorageDeleteOptions,
    ) -> Result<StorageDeleteResult, SharedError>;
}
