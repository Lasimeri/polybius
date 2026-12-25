//! Port of `packages/services/src/session/claude-native/claudeNativeImportedSessionTypes.ts`
//! (18 lines).
//!
//! A session of another command line (Claude Code), as it is read for the import.
//!
//! [`ClaudeNativeImportedSessionSource`] has no Debug, because it holds the messages of a
//! conversation.
//!
//! Types only, proven by the files that use them.

use serde::{Deserialize, Serialize};
use zc_shared::zcode_task_types_core::{ZCodePersistedMessage, ZCodeTaskPersistStatus};

/// Where an imported session comes from: the other command line. It has nothing to do with the
/// provider of the agent's runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClaudeNativeImportSourceProvider {
    /// `"claude"`
    #[serde(rename = "claude")]
    Claude,
}

/// By which migration a session came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClaudeNativeMigrationSource {
    /// `"claudeCode"`
    #[serde(rename = "claudeCode")]
    ClaudeCode,
}

/// A session to import.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeNativeImportedSessionSource {
    /// Where it comes from.
    pub provider: ClaudeNativeImportSourceProvider,
    /// The session.
    pub session_id: String,
    /// The workspace it ran in.
    pub workspace_path: String,
    /// The file it is read from.
    pub source_path: String,
    /// When it began (epoch milliseconds).
    pub created_at: i64,
    /// When it changed last (epoch milliseconds).
    pub updated_at: i64,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ZCodeTaskPersistStatus>,
    /// By which migration it came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_source: Option<ClaudeNativeMigrationSource>,
    /// The messages.
    pub messages: Vec<ZCodePersistedMessage>,
}
