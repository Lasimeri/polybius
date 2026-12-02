//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/project-memory.ts`: the project
//! memory root of a runtime whose memory is enabled, and which task types are main memory tasks.
//!
//! WAITS ON (lane t8, its part 5): `resolve_project_memory_root` and its input struct
//! `ProjectMemoryRootInput` (`cli_storage_root`, `workspace_identity`, `workspace_path`) in
//! `memory/project_root.rs`. Written against those predicted names, wrapped until they exist.

#[cfg(any())]
mod unverified {
    use zc_contracts::interfaces::session_store_port::SessionTaskType;

    use crate::memory::project_root::{ProjectMemoryRootInput, resolve_project_memory_root};
    use crate::runtime::types::AgentRuntimeConfig;

    /// `resolveEnabledProjectMemoryRoot`.
    pub fn resolve_enabled_project_memory_root(
        config: &AgentRuntimeConfig,
        workspace_path: &str,
    ) -> Option<String> {
        let memory = config.memory.as_ref()?;
        if memory.enabled != Some(true) || memory.use_ == Some(false) {
            return None;
        }
        let cli_storage_root = memory
            .cli_storage_root
            .as_deref()
            .filter(|root| !root.is_empty())?;
        if !is_main_memory_task_type(config.task_type) {
            return None;
        }

        Some(resolve_project_memory_root(&ProjectMemoryRootInput {
            cli_storage_root: cli_storage_root.to_string(),
            workspace_identity: memory.workspace_identity.clone(),
            workspace_path: workspace_path.to_string(),
        }))
    }

    /// `isMainMemoryTaskType`.
    pub fn is_main_memory_task_type(task_type: Option<SessionTaskType>) -> bool {
        matches!(
            task_type,
            None | Some(
                SessionTaskType::Interactive
                    | SessionTaskType::Fork
                    | SessionTaskType::SelectionSideChat
                    | SessionTaskType::WorkflowParent
            )
        )
    }
} // mod unverified
