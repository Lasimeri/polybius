//! Port of `packages/services/src/session/sessionMailbox.ts` (16 lines).
//!
//! A message that one session sends to another, and what became of it.
//!
//! [`SessionMessageSendRequested`] and [`SessionMessageDeliveryResult`] have no Debug, because the
//! first holds the text of a message and the second a free error text.
//!
//! Types only, proven by the files that use them.

use serde::{Deserialize, Serialize};

/// A message to deliver.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMessageSendRequested {
    /// The text.
    pub content: String,
    /// When it was written.
    pub created_at: String,
    /// The session that sends it.
    pub from_session_id: String,
    /// The message.
    pub message_id: String,
    /// The request.
    pub request_id: String,
    /// The session it goes to.
    pub to_session_id: String,
}

/// Whether a message arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionMessageDeliveryStatus {
    /// `"success"`
    Success,
    /// `"failed"`
    Failed,
}

/// What became of a message.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMessageDeliveryResult {
    /// Why it did not arrive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The message.
    pub message_id: String,
    /// The request.
    pub request_id: String,
    /// The session it went to.
    pub session_id: String,
    /// Whether it arrived.
    pub status: SessionMessageDeliveryStatus,
}
