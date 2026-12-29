//! Port of `packages/services/src/memory/memory.ts` (65 lines): the service of an agent's memory
//! files and of the project memories of the local profile.
//!
//! Parameters are taken member by member. Names of the port for what the original writes in place:
//! [`ProjectMemoryFileKind`], [`ProjectMemoryFileContent`].
//!
//! ANSWERS WITH ONE MEMBER are that member here. Whoever puts one on a wire writes the original's
//! object:
//! - `load_memory`: `{ memory }`, null where the port answers None;
//! - `get_user_memory_directory`: `{ path }`.
//!
//! Notes:
//! - `updated_at` is a number of milliseconds that can have a fraction: the original hands on the
//!   `mtimeMs` of the file (read, not probed).
//! - No method takes a cancel token: each reads or writes local files (judged).
//! - `SharedError` has no member for an error's code. How an error carries one of the two codes is
//!   settled with memoryService.ts, which raises them.
//!
//! No Debug: every type but [`ProjectMemoryFileKind`]. They hold paths, labels and contents of a
//! user's files.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them; no type has a serde form, because none crosses a wire in one process.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::memory::{Memory, MemoryConfig};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub const PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE: &str =
    "PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED";
pub const PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE: &str = "PROJECT_MEMORY_FILE_CHANGED";

/// One file of a project memory.
#[derive(Clone, PartialEq)]
pub struct ProjectMemoryFileSummary {
    pub name: String,
    /// The real path, which the memory service has checked to lie inside the local root of the
    /// project memories.
    pub path: String,
    pub kind: ProjectMemoryFileKind,
    /// In bytes.
    pub size: u64,
    pub updated_at: f64,
}

/// Whether a file is the index of a project memory or one of its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectMemoryFileKind {
    Index,
    Item,
}

/// The project memory of one workspace.
#[derive(Clone, PartialEq)]
pub struct ProjectMemoryWorkspaceSummary {
    pub id: String,
    pub label: String,
    pub updated_at: f64,
    pub files: Vec<ProjectMemoryFileSummary>,
}

/// What [`IMemoryService::read_project_memory_file`] answers.
#[derive(Clone, PartialEq)]
pub struct ProjectMemoryFileContent {
    pub content: String,
    pub updated_at: f64,
}

pub trait IMemoryService: Send + Sync {
    /// Loads the memory file of an agent (`claude`, `gemini` and so on); None when there is none.
    fn load_memory(
        &self,
        workspace_path: &str,
        agent_id: &str,
    ) -> Result<Option<Memory>, SharedError>;

    /// Saves the configuration of a memory.
    fn save_memory(
        &self,
        workspace_path: &str,
        agent_id: &str,
        config: &MemoryConfig,
    ) -> Result<(), SharedError>;

    /// Empties a memory.
    fn clear_memory(&self, workspace_path: &str, agent_id: &str) -> Result<(), SharedError>;

    /// The path of the directory of the user's own memory, which exists when this returns.
    fn get_user_memory_directory(&self) -> Result<String, SharedError>;

    /// The project memories of the local profile that can be looked at.
    fn list_project_memories(&self) -> Result<Vec<ProjectMemoryWorkspaceSummary>, SharedError>;

    /// Reads one Markdown file of a project memory as it stands.
    fn read_project_memory_file(
        &self,
        workspace_id: &str,
        file_name: &str,
    ) -> Result<ProjectMemoryFileContent, SharedError>;
}

pub const I_MEMORY_SERVICE: ServiceDescriptor<dyn IMemoryService> =
    create_service_descriptor(ServiceChannels::Memory.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{
        I_MEMORY_SERVICE, PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE,
        PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_probe.out");

    #[test]
    fn the_descriptor_and_the_error_codes_are_the_originals() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "memory/memory.ts")
            .expect("the record holds the row");
        let texts = &row["texts"];
        let cases = [
            (
                "the channel",
                &row["descriptor"]["channelName"],
                I_MEMORY_SERVICE.channel_name,
            ),
            (
                "the code of the preview limit",
                &texts["PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE"],
                PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE,
            ),
            (
                "the code of the changed file",
                &texts["PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE"],
                PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE,
            ),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(_, original, port)| *original != port)
            .map(|(name, _, _)| *name)
            .collect();
        assert!(failed.is_empty(), "cases: {}", failed.join(", "));
    }
}
