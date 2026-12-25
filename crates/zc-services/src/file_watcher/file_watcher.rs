//! Port of `packages/services/src/fileWatcher/fileWatcher.ts` (25 lines): the contract of the
//! service that watches paths.
//!
//! One watcher stands for one path. A folder that is opened in the interface is watched without
//! what lies below it; the state of a whole workspace, such as that of git, is watched with it.
//!
//! Types only, proven by the files that use them. In the original the names `onDynamic*` tell the
//! RPC channel how to route an event; that is glue between processes and has no port.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! Names added for the shapes that the original writes in place: [`FileWatchParams`],
//! [`FileWatcherId`].

use zc_rpc::foundation::Event;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::protocol::FileWatchEvent;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What to watch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileWatchParams {
    /// The path.
    pub path: String,
    /// Whether everything below it is watched too.
    pub recursive: Option<bool>,
}

/// Names a watcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileWatcherId {
    /// The id.
    pub id: String,
}

/// Watches paths of the file system.
pub trait IFileWatcherService: Send + Sync {
    /// Begins to watch a path. The answer names the watcher, for its end and its event.
    fn watch(&self, params: &FileWatchParams) -> Result<FileWatcherId, SharedError>;

    /// Ends a watcher and releases what it holds.
    fn unwatch(&self, params: &FileWatcherId) -> Result<(), SharedError>;

    /// Ends every watcher; the host releases the handles of the system by it when it exits.
    fn dispose_all(&self);

    /// The changes that one watcher sees.
    fn on_dynamic_change(&self, id: &str) -> Event<FileWatchEvent>;
}

pub const I_FILE_WATCHER_SERVICE: ServiceDescriptor<dyn IFileWatcherService> =
    create_service_descriptor(ServiceChannels::FileWatcher.as_str());
