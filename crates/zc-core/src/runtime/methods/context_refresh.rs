//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/context-refresh.ts` (50 lines):
//! rebuilding the context prefix of the message history after a model, output style or language
//! change.
//!
//! The whole file compiles (eleventh run).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `runtime` is `&AgentRuntime`, one lock per stretch,
//! released before each call of another runtime function. The original returns the history's
//! read-only array; this port returns a copy of the entries. A failed `build()` (the original
//! throws) is `Err`.

use std::sync::Arc;

use zc_contracts::model::model::Model;

use crate::agent::message_history::{
    MessageHistoryInput, RuntimeMessageEntry, count_context_prefix_messages,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_methods::ContextBuilderFromSnapshotOptions;
use crate::runtime::methods::context::{
    create_config_only_context_snapshot, create_context_builder_from_snapshot,
};
use crate::runtime::methods::context_history_entries::build_context_history_entries;
use crate::runtime::types::RuntimeError;

/// The `options` of `rebuildContextPrefix`.
#[derive(Clone, Default)]
pub struct RebuildContextPrefixOptions {
    /// `model`.
    pub model: Option<Arc<dyn Model>>,
    /// `turnRequestEntries`.
    pub turn_request_entries: Option<Vec<RuntimeMessageEntry>>,
}

fn as_inputs(entries: &[RuntimeMessageEntry]) -> Vec<MessageHistoryInput> {
    entries
        .iter()
        .map(|entry| MessageHistoryInput::Entry(Box::new(entry.clone())))
        .collect()
}

/// `rebuildContextPrefix(runtime, options = {})`.
pub fn rebuild_context_prefix(
    runtime: &AgentRuntime,
    options: RebuildContextPrefixOptions,
) -> Result<Vec<RuntimeMessageEntry>, RuntimeError> {
    let (has_builder, context_initialized, working_directory, memory_root, memory_index_content) = {
        let internal = runtime.lock();
        (
            internal.context_builder.is_some(),
            internal.context_initialized,
            internal.working_directory.clone(),
            internal.memory_root.clone(),
            internal.memory_index_content.clone(),
        )
    };
    if !has_builder || !context_initialized {
        // Before the first context initialization a model / outputStyle / language change can
        // only refresh the synchronous preview; the config-only fallback envInfo must not be
        // written into config.envInfo, or the real context source would think envInfo was
        // given explicitly from outside and skip the platform and git probes.
        if has_builder {
            let snapshot = create_config_only_context_snapshot(runtime, &working_directory);
            let builder = create_context_builder_from_snapshot(
                runtime,
                &snapshot,
                memory_root.as_deref(),
                Some(ContextBuilderFromSnapshotOptions {
                    memory_index_content,
                    model: options.model.clone(),
                    persist_env_info: Some(false),
                }),
            )?;
            runtime.lock().context_builder = Some(builder);
        }
        return Ok(match options.turn_request_entries {
            Some(entries) => entries,
            None => runtime
                .lock()
                .message_history
                .borrow_read_only_runtime_entries()
                .to_vec(),
        });
    }

    let context_snapshot = runtime.lock().context_source_snapshot.clone();
    let context_snapshot = match context_snapshot {
        Some(snapshot) => snapshot,
        None => create_config_only_context_snapshot(runtime, &working_directory),
    };
    let builder = create_context_builder_from_snapshot(
        runtime,
        &context_snapshot,
        memory_root.as_deref(),
        Some(ContextBuilderFromSnapshotOptions {
            memory_index_content,
            model: options.model.clone(),
            persist_env_info: None,
        }),
    )?;
    let effective_context_result = builder
        .build()
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    let context_entries = build_context_history_entries(&effective_context_result);
    let mut internal = runtime.lock();
    internal.context_builder = Some(builder);
    let canonical_entries = internal
        .message_history
        .borrow_read_only_runtime_entries()
        .to_vec();
    let canonical_inputs = as_inputs(&canonical_entries);
    let canonical_conversation_entries =
        &canonical_entries[count_context_prefix_messages(&canonical_inputs)..];

    internal.latest_context_build_result = Some(effective_context_result);
    let mut replaced = as_inputs(&context_entries);
    replaced.extend(as_inputs(canonical_conversation_entries));
    internal.message_history.replace_messages(&replaced);

    let Some(turn_entries) = options.turn_request_entries else {
        return Ok(internal
            .message_history
            .borrow_read_only_runtime_entries()
            .to_vec());
    };
    let turn_inputs = as_inputs(&turn_entries);
    let mut entries = context_entries;
    entries.extend_from_slice(&turn_entries[count_context_prefix_messages(&turn_inputs)..]);
    Ok(entries)
}

/// Tests over a constructed runtime, values from `lanes/t5/runtime_tests_probe.ts` (rows
/// `refresh.*`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::methods::context::ensure_context_initialized;
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn rebuild_before_initialization_keeps_the_history_and_creates_no_builder() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let entries = rebuild_context_prefix(&runtime, RebuildContextPrefixOptions::default())
            .expect("rebuilds");
        assert_eq!(entries.len(), 0);
        assert!(runtime.lock().context_builder.is_none());
    }

    #[test]
    fn rebuild_after_initialization_replaces_the_prefix_in_place() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        ensure_context_initialized(&runtime, &test_trace(), None).expect("initializes");
        let before = runtime
            .lock()
            .message_history
            .borrow_read_only_runtime_entries()
            .len();
        let entries = rebuild_context_prefix(&runtime, RebuildContextPrefixOptions::default())
            .expect("rebuilds");
        assert_eq!((before, entries.len()), (3, 3));
    }
}
