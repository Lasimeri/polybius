//! Port of `packages/services/src/broadcast/broadcast.ts` (54 lines): the contract of the service
//! that keeps the state of several windows alike.
//!
//! A message leaves one window and reaches the others through the main process. The channels that
//! carry it between processes in the original are glue and have no port; the contract stands
//! without them.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! [`BroadcastMessage`] has no Debug: its payload is whatever a sender put into it. The token of a
//! [`BroadcastClaimLease`] is no credential; it tells one reservation of a key from the next.

use serde_json::Value;
use zc_rpc::foundation::Event;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// A message to the other windows.
#[derive(Clone, PartialEq)]
pub struct BroadcastMessage {
    /// The channel, such as `"state:theme"` or `"state:locale"`.
    pub channel: String,
    /// The content.
    pub payload: Value,
    /// The window that sent it. The hub fills it in; a receiver can leave out its own messages
    /// by it.
    pub source_window_id: Option<i64>,
}

/// A temporary reservation of a key among the windows. The token makes its commit and its release
/// safe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastClaimLease {
    /// The key.
    pub key: String,
    /// The token of this reservation.
    pub token: String,
}

/// What a request for a reservation answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BroadcastClaimAcquireResult {
    /// `"acquired"`: the key is reserved.
    Acquired {
        /// The reservation.
        lease: BroadcastClaimLease,
    },
    /// `"busy"`: another holds a reservation.
    Busy {
        /// How long to wait before the next attempt.
        retry_after_ms: u64,
    },
    /// `"committed"`: the key is claimed for good.
    Committed,
    /// `"unavailable"`: no claim can be made.
    Unavailable,
}

/// Sends messages to the other windows and claims keys among them.
pub trait IBroadcastService: Send + Sync {
    /// Sends a message.
    fn send(&self, message: &BroadcastMessage) -> Result<(), SharedError>;

    /// Asks for a temporary reservation with a token. After `Busy` the caller can ask again when
    /// the time it names has passed.
    fn acquire_claim(&self, key: &str) -> Result<BroadcastClaimAcquireResult, SharedError>;

    /// Turns a reservation into a claim that lasts as long as the application's process.
    fn commit_claim(&self, lease: &BroadcastClaimLease) -> Result<(), SharedError>;

    /// Releases a reservation that is not committed yet. A token that comes too late does not
    /// touch the one who holds the key now.
    fn release_claim(&self, lease: &BroadcastClaimLease) -> Result<(), SharedError>;

    /// Claims a key at once within the application's process; true for the first caller alone.
    fn try_claim(&self, key: &str) -> Result<bool, SharedError>;

    /// The messages of the other windows.
    fn on_message(&self) -> Event<BroadcastMessage>;
}

pub const I_BROADCAST_SERVICE: ServiceDescriptor<dyn IBroadcastService> =
    create_service_descriptor(ServiceChannels::Broadcast.as_str());
