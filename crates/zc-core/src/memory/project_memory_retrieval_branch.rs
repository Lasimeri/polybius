//! Port of `apps/zcode-cli/packages/core/src/memory/project-memory-retrieval-branch.ts`: which
//! project memory retrieval branch is active.

/// `"default-index" | "semantic-recall"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectMemoryRetrievalBranch {
    /// The `MEMORY.md` index is loaded into the context.
    DefaultIndex,
    /// Memories are recalled semantically.
    SemanticRecall,
}

/// The default branch keeps semantic recall off; a future switch changes only this value.
const PROJECT_MEMORY_SEMANTIC_RECALL_ENABLED: bool = false;

/// The branch for a semantic recall setting.
pub fn resolve_project_memory_retrieval_branch(
    semantic_recall_enabled: bool,
) -> ProjectMemoryRetrievalBranch {
    if semantic_recall_enabled {
        ProjectMemoryRetrievalBranch::SemanticRecall
    } else {
        ProjectMemoryRetrievalBranch::DefaultIndex
    }
}

/// The active branch.
pub const ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH: ProjectMemoryRetrievalBranch =
    if PROJECT_MEMORY_SEMANTIC_RECALL_ENABLED {
        ProjectMemoryRetrievalBranch::SemanticRecall
    } else {
        ProjectMemoryRetrievalBranch::DefaultIndex
    };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_index_is_active() {
        assert_eq!(
            ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH,
            ProjectMemoryRetrievalBranch::DefaultIndex
        );
        assert_eq!(
            resolve_project_memory_retrieval_branch(true),
            ProjectMemoryRetrievalBranch::SemanticRecall
        );
    }
}
