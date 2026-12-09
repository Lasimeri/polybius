//! Port of `apps/zcode-cli/packages/core/src/memory/recall/index.ts` (41 lines): the barrel of
//! the memory recall and its session budget.
//!
//! Difference: the re-export of `runMemorySelector` waits with it (`memory/recall/selector.rs`:
//! `auxiliaryModelOptions` of `model/auxiliary_model_options.rs`, lanes t1/t3, is a one-line
//! skeleton; request R-T8-5).
//!
//! Every expected value in the tests is pinned by `lanes/t8/step6_probe.ts`.

use std::collections::HashSet;

use zc_json::utf16;

pub use super::content::{format_relevant_memory_attachment, read_recalled_memories};
pub use super::manifest::{
    format_memory_manifest, get_memory_recall_manifest, scan_memory_manifest,
};
pub use super::selector::{RunMemorySelectorInput, run_memory_selector};
pub use super::selector::{
    build_memory_selector_request, filter_memory_selections, find_latest_memory_recall_query,
    is_memory_recall_query_eligible,
};
pub use super::types::{
    MemoryManifestEntry, MemoryRecallState, MemoryRecallType, MemorySelectorResult, RecalledMemory,
};

/// `MEMORY_RECALL_SESSION_CHARACTER_LIMIT`: UTF-16 units of recalled content per session.
pub const MEMORY_RECALL_SESSION_CHARACTER_LIMIT: usize = 61_440;

/// `createMemoryRecallState`.
pub fn create_memory_recall_state() -> MemoryRecallState {
    MemoryRecallState {
        manifest: None,
        recalled_content_characters: 0,
        recalled_paths: HashSet::new(),
        selector_messages: None,
    }
}

/// `canStartMemoryRecall`.
pub fn can_start_memory_recall(state: &MemoryRecallState) -> bool {
    state.recalled_content_characters < MEMORY_RECALL_SESSION_CHARACTER_LIMIT
}

/// `recordRecalledMemories`.
pub fn record_recalled_memories(state: &mut MemoryRecallState, memories: &[RecalledMemory]) {
    for memory in memories {
        state.recalled_paths.insert(memory.file_path.clone());
        state.recalled_content_characters += utf16::len(&memory.content);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(content: String, file_path: &str) -> RecalledMemory {
        RecalledMemory {
            content,
            file_path: file_path.to_string(),
            header: String::new(),
            limit: None,
            mtime_ms: 0.0,
            revision_id: None,
            size_bytes: 0,
        }
    }

    // The probe printed: a fresh state may start; after 3 + 61,436 units it holds 61,440 and
    // may not; one more unit of an already recalled path gives 61,441 and the same two paths.
    #[test]
    fn the_session_budget_counts_utf16_units_like_the_original() {
        let mut state = create_memory_recall_state();
        assert!(can_start_memory_recall(&state));
        record_recalled_memories(
            &mut state,
            &[
                memory("\u{1F600}ab".to_string(), "/m/a.md"),
                memory("x".repeat(61_436), "/m/b.md"),
            ],
        );
        assert_eq!(state.recalled_content_characters, 61_440);
        assert!(!can_start_memory_recall(&state));
        record_recalled_memories(&mut state, &[memory("y".to_string(), "/m/a.md")]);
        assert_eq!(state.recalled_content_characters, 61_441);
        let mut paths: Vec<&str> = state.recalled_paths.iter().map(String::as_str).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["/m/a.md", "/m/b.md"]);
        assert!(!can_start_memory_recall(&state));
    }
}
