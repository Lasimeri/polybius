//! Port of `apps/zcode-cli/packages/core/src/memory/recall/types.ts` (35 lines): the memory
//! recall types and the per-session recall state.
//!
//! Differences from the original: `mtimeMs` is the file system's `f64` milliseconds;
//! `recalledPaths: Set<string>` is a `HashSet` (it is only asked for membership);
//! `recalledContentCharacters` counts UTF-16 units, as `content.length` does.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use zc_contracts::model::index::ModelInputMessage;

/// `MEMORY_RECALL_TYPES`.
pub const MEMORY_RECALL_TYPES: [MemoryRecallType; 4] = [
    MemoryRecallType::User,
    MemoryRecallType::Feedback,
    MemoryRecallType::Project,
    MemoryRecallType::Reference,
];

/// `MemoryRecallType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MemoryRecallType {
    /// `"user"`
    #[serde(rename = "user")]
    User,
    /// `"feedback"`
    #[serde(rename = "feedback")]
    Feedback,
    /// `"project"`
    #[serde(rename = "project")]
    Project,
    /// `"reference"`
    #[serde(rename = "reference")]
    Reference,
}

impl MemoryRecallType {
    /// The literal text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Feedback => "feedback",
            Self::Project => "project",
            Self::Reference => "reference",
        }
    }
}

/// `MemoryManifestEntry`.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryManifestEntry {
    /// `description?`
    pub description: Option<String>,
    /// `filePath`
    pub file_path: String,
    /// `filename`: the path relative to the memory root, `/`-separated.
    pub filename: String,
    /// `mtimeMs`
    pub mtime_ms: f64,
    /// `type?`
    pub type_: Option<MemoryRecallType>,
}

/// `MemorySelectorResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemorySelectorResult {
    /// `selectedKnowledgeIds`
    pub selected_knowledge_ids: Vec<String>,
    /// `selectedMemories`
    pub selected_memories: Vec<String>,
}

/// `RecalledMemory`.
#[derive(Debug, Clone, PartialEq)]
pub struct RecalledMemory {
    /// `content`
    pub content: String,
    /// `filePath`
    pub file_path: String,
    /// `header`
    pub header: String,
    /// `limit?`: the number of lines kept when the content was truncated.
    pub limit: Option<usize>,
    /// `mtimeMs`
    pub mtime_ms: f64,
    /// `revisionId?`
    pub revision_id: Option<String>,
    /// `sizeBytes`
    pub size_bytes: i64,
}

/// `MemoryRecallState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryRecallState {
    /// `manifest?`
    pub manifest: Option<Vec<MemoryManifestEntry>>,
    /// `recalledContentCharacters`
    pub recalled_content_characters: usize,
    /// `recalledPaths`
    pub recalled_paths: HashSet<String>,
    /// `selectorMessages?`
    pub selector_messages: Option<Vec<ModelInputMessage>>,
}
