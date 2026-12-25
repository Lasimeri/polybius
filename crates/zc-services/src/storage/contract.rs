//! Port of `packages/services/src/storage/contract.ts` (35 lines): the public contract of the
//! storage module, which serves the storage page of the resource manager.
//!
//! Only this file is imported from outside the module; how it scans and which rules it cleans by
//! stay inside. The data types have their one home in [`zc_shared::storage`] and are passed on
//! here, as in the original.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.

use zc_rpc::foundation::Event;

pub use zc_shared::storage::{
    StorageCategoryId, StorageCategoryUsage, StorageCleanRequest, StorageCleanResult,
    StorageCleanability, StorageEntryUsage, StorageManagementApi, StoragePathError, StorageRootId,
    StorageRootSpec, StorageRootUsage, StorageScanStatus, StorageUsageSnapshot, StorageVolume,
    StorageVolumeGroup,
};

/// The storage service. One instance belongs to the main process, for the window of the resource
/// manager; it is no service of the collection and so has no descriptor.
pub trait IStorageService: StorageManagementApi {
    /// The progress of a scan.
    fn on_scan_progress(&self) -> Event<StorageUsageSnapshot>;

    /// Cancels a running scan and releases the source of the event.
    fn dispose(&self);
}
