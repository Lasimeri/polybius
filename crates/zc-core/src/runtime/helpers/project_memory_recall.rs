//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/project-memory-recall.ts` (312
//! lines): the semantic project memory recall of a turn, prefetched in the background and
//! injected as a `relevant_memory` system reminder once it has settled.
//!
//! Deviations:
//! - The prefetch is written by a background thread and read by the runtime, so its `memories`
//!   and `settled` are shared cells (`Arc<Mutex<_>>`, `Arc<AtomicBool>`); the `AbortController`
//!   is a `CancelToken`; `detachTurnAbort` is a shared closure that drops the `CancelGuard` of
//!   the forwarded turn cancellation.
//! - The original hands the prefetch the runtime's `memoryRecallState` object and mutates it
//!   from the background. Here the prefetch works on a copy and writes it back into the
//!   runtime under the lock while the prefetch is still the runtime's current one (identity of
//!   its `settled` cell): `resetProjectMemoryRecall` and `invalidateProjectMemoryRecallPaths`
//!   dispose the prefetch before they replace the state, which is the moment the original's
//!   object stops being the runtime's. No lock is held across a model or file call.
//! - The agent telemetry wrapper (`agentTelemetry.detached(..).run`) is not ported (PORTING.md
//!   section 7, telemetry). The Rust callees (`getMemoryRecallManifest`, `runMemorySelector`,
//!   `readRecalledMemories`) do not fail (a failure selects or reads nothing), so the
//!   original's `catch` branch and `isAbortError` have no input and are not carried.
//! - `selectorModel` wraps the model with `with_model_invocation_context`; the selector gets
//!   an empty invocation context, over which the wrapper merges the original's layer.
//! - `ReadFileStateMap` hands out no keys: `invalidateProjectMemoryRecallPaths` rebuilds an
//!   entry's key from its path, offset and limit (the three parts `createReadFileStateKey`
//!   joins) to delete it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelRequest};
use zc_contracts::telemetry::index::{ModelApiCallObservation, ModelApiOperation};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelGuard, CancelReason, CancelToken};

use crate::agent::message_history::{RuntimeMessageEntry, system_reminder_attachment_entry};
use crate::memory::project_memory_retrieval_branch::ProjectMemoryRetrievalBranch;
use crate::memory::recall::content::{
    ReadRecalledMemoriesInput, format_relevant_memory_attachment, read_recalled_memories,
};
use crate::memory::recall::index::{
    MemoryManifestEntry, MemoryRecallState, RecalledMemory, can_start_memory_recall,
    create_memory_recall_state, record_recalled_memories,
};
use crate::memory::recall::manifest::{GetMemoryRecallManifestInput, get_memory_recall_manifest};
use crate::memory::recall::selector::{
    FilterMemorySelectionsInput, RunMemorySelectorInput, filter_memory_selections,
    find_latest_memory_recall_query, is_memory_recall_query_eligible, run_memory_selector,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::runtime_model::with_model_invocation_context;
use crate::system_reminder::source::SystemReminderSource;
use crate::tool::path_normalization::ToolPathPlatform;
use crate::tool::read_file_state::{
    create_read_file_state_key, create_read_file_state_path_key, normalize_read_file_state_mtime_ms,
};
use crate::tool::types::{ReadFileStateEntry, ReadFileStateMap};

/// `PrefetchedMemory`.
#[derive(Debug, Clone)]
pub struct PrefetchedMemory {
    /// `entry`.
    pub entry: MemoryManifestEntry,
    /// `memory`.
    pub memory: RecalledMemory,
}

/// `ProjectMemoryRecallPrefetch["detachTurnAbort"]`.
pub type DetachTurnAbort = Arc<dyn Fn() + Send + Sync>;

/// `ProjectMemoryRecallPrefetch`.
#[derive(Clone)]
pub struct ProjectMemoryRecallPrefetch {
    /// `abortController`.
    pub abort_controller: CancelToken,
    /// `consumed`.
    pub consumed: bool,
    /// `detachTurnAbort`.
    pub detach_turn_abort: DetachTurnAbort,
    /// `memories`, filled by the background prefetch.
    pub memories: Arc<Mutex<Vec<PrefetchedMemory>>>,
    /// `settled`, set by the background prefetch.
    pub settled: Arc<AtomicBool>,
}

impl std::fmt::Debug for ProjectMemoryRecallPrefetch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectMemoryRecallPrefetch")
            .field("abort_controller", &self.abort_controller)
            .field("consumed", &self.consumed)
            .field("memories", &self.memories)
            .field("settled", &self.settled)
            .finish_non_exhaustive()
    }
}

/// The input of `startProjectMemoryRecallPrefetch`.
pub struct StartProjectMemoryRecallPrefetchInput {
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `turnAbortSignal`.
    pub turn_abort_signal: CancelToken,
}

/// `startProjectMemoryRecallPrefetch`.
pub fn start_project_memory_recall_prefetch(
    runtime: &AgentRuntime,
    input: StartProjectMemoryRecallPrefetchInput,
    retrieval_branch: ProjectMemoryRetrievalBranch,
) {
    if retrieval_branch != ProjectMemoryRetrievalBranch::SemanticRecall {
        return;
    }
    let Some(runtime_handle) = runtime.weak().upgrade() else {
        return;
    };
    let mut state = runtime.lock();
    if state.memory_recall_prefetch.is_some() {
        return;
    }
    let (Some(root_dir), Some(_)) = (state.memory_root.clone(), state.file_system_port.as_ref())
    else {
        return;
    };
    // The selector must get a strict JSON Schema; never pick another provider or model.
    if !input.model.properties().supports_json_schema_output {
        return;
    }
    if !can_start_memory_recall(&state.memory_recall_state) {
        return;
    }

    let query =
        find_latest_memory_recall_query(state.message_history.borrow_read_only_runtime_entries());
    if !is_memory_recall_query_eligible(query.as_deref()) {
        return;
    }
    if has_recalled_every_manifest_entry(&state.memory_recall_state) {
        return;
    }

    let abort_controller = CancelToken::new();
    let prefetch = ProjectMemoryRecallPrefetch {
        abort_controller: abort_controller.clone(),
        consumed: false,
        detach_turn_abort: forward_turn_abort(&input.turn_abort_signal, &abort_controller),
        memories: Arc::new(Mutex::new(Vec::new())),
        settled: Arc::new(AtomicBool::new(false)),
    };
    state.memory_recall_prefetch = Some(prefetch.clone());

    let read_file_state_snapshot: ReadFileStateMap = state
        .read_file_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let recalled_paths_snapshot = state.memory_recall_state.recalled_paths.clone();
    let recall_state = state.memory_recall_state.clone();
    drop(state);
    drop(zc_rt::registry::spawn("project-memory-recall", move || {
        let memories = prefetch_project_memories(
            &runtime_handle,
            PrefetchProjectMemoriesInput {
                abort_signal: abort_controller,
                model: input.model,
                query: query.unwrap_or_default(),
                read_file_state_snapshot,
                recalled_paths_snapshot,
                root_dir,
                state: recall_state,
                prefetch_settled: Arc::clone(&prefetch.settled),
                trace_context: input.trace_context,
            },
        );
        *prefetch
            .memories
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = memories;
        prefetch.settled.store(true, Ordering::SeqCst);
        (prefetch.detach_turn_abort)();
    }));
}

/// `consumeSettledProjectMemoryRecall`.
pub fn consume_settled_project_memory_recall(
    runtime: &AgentRuntime,
    retrieval_branch: ProjectMemoryRetrievalBranch,
) -> Option<RuntimeMessageEntry> {
    if retrieval_branch != ProjectMemoryRetrievalBranch::SemanticRecall {
        return None;
    }
    let mut state = runtime.lock();
    let prefetch = state.memory_recall_prefetch.as_mut()?;
    if !prefetch.settled.load(Ordering::SeqCst) || prefetch.consumed {
        return None;
    }
    prefetch.consumed = true;
    let prefetched = prefetch
        .memories
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();

    let manifest = state
        .memory_recall_state
        .manifest
        .clone()
        .unwrap_or_else(|| prefetched.iter().map(|item| item.entry.clone()).collect());
    let selected_filenames: Vec<String> = prefetched
        .iter()
        .map(|item| item.entry.filename.clone())
        .collect();
    let read_file_state = Arc::clone(&state.read_file_state);
    let mut read_file_state = read_file_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let eligible_entries = filter_memory_selections(FilterMemorySelectionsInput {
        manifest: &manifest,
        read_file_state: Some(&read_file_state),
        recalled_paths: &state.memory_recall_state.recalled_paths,
        selected_filenames: &selected_filenames,
    });
    let memories = match_prefetched_memories(&prefetched, &eligible_entries);
    if memories.is_empty() {
        return None;
    }

    // The recalled text is a read for the model: sync the read state for later Edit/Write.
    let read_at = (state.now)();
    let platform = ToolPathPlatform::default();
    for memory in &memories {
        let limit = memory.limit.map(|limit| limit as i64);
        read_file_state.set(
            create_read_file_state_key(&memory.file_path, None, limit, platform),
            ReadFileStateEntry {
                content: memory.content.clone(),
                is_partial_view: false,
                limit,
                mtime_ms: normalize_read_file_state_mtime_ms(Some(memory.mtime_ms)),
                offset: None,
                path: memory.file_path.clone(),
                read_at,
                revision_id: memory.revision_id.clone(),
                size_bytes: Some(memory.size_bytes),
                source_tool: None,
            },
        );
    }
    drop(read_file_state);
    let entry = RuntimeMessageEntry::Attachment(system_reminder_attachment_entry(
        SystemReminderSource::RelevantMemory,
        format_relevant_memory_attachment(&memories),
    ));
    state
        .message_history
        .add_entries(std::slice::from_ref(&entry));
    record_recalled_memories(&mut state.memory_recall_state, &memories);
    Some(entry)
}

/// `disposeProjectMemoryRecallPrefetch`.
pub fn dispose_project_memory_recall_prefetch(runtime: &AgentRuntime) {
    let Some(prefetch) = runtime.lock().memory_recall_prefetch.take() else {
        return;
    };
    (prefetch.detach_turn_abort)();
    if !prefetch.abort_controller.is_cancelled() {
        prefetch
            .abort_controller
            .cancel(CancelReason::Other(String::new()));
    }
}

/// `resetProjectMemoryRecall`.
pub fn reset_project_memory_recall(runtime: &AgentRuntime) {
    dispose_project_memory_recall_prefetch(runtime);
    runtime.lock().memory_recall_state = create_memory_recall_state();
}

/// `invalidateProjectMemoryRecallPaths`.
pub fn invalidate_project_memory_recall_paths(runtime: &AgentRuntime, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    // A settled but unconsumed prefetch still holds the old text: drop it first.
    dispose_project_memory_recall_prefetch(runtime);
    let platform = ToolPathPlatform::default();
    let touched_path_keys: HashSet<String> = paths
        .iter()
        .map(|path| create_read_file_state_path_key(path, platform))
        .collect();

    let mut state = runtime.lock();
    {
        let mut read_file_state = state
            .read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let touched_keys: Vec<String> = read_file_state
            .values()
            .filter(|entry| {
                touched_path_keys.contains(&create_read_file_state_path_key(&entry.path, platform))
            })
            .map(|entry| {
                create_read_file_state_key(&entry.path, entry.offset, entry.limit, platform)
            })
            .collect();
        for key in touched_keys {
            read_file_state.delete(&key);
        }
    }
    state
        .memory_recall_state
        .recalled_paths
        .retain(|recalled_path| {
            !touched_path_keys.contains(&create_read_file_state_path_key(recalled_path, platform))
        });

    state.memory_recall_state.manifest = None;
    state.memory_recall_state.selector_messages = None;
}

/// The input of `prefetchProjectMemories`.
struct PrefetchProjectMemoriesInput {
    abort_signal: CancelToken,
    model: Arc<dyn Model>,
    query: String,
    read_file_state_snapshot: ReadFileStateMap,
    recalled_paths_snapshot: HashSet<String>,
    root_dir: String,
    /// `state`: a copy of the runtime's recall state, written back by
    /// [`write_back_recall_state`].
    state: MemoryRecallState,
    /// The `settled` cell of the prefetch: its identity tells whether the prefetch is still the
    /// runtime's current one.
    prefetch_settled: Arc<AtomicBool>,
    trace_context: TraceContext,
}

/// Writes the prefetch's recall state back while the prefetch is still the runtime's.
fn write_back_recall_state(
    runtime: &AgentRuntime,
    prefetch_settled: &Arc<AtomicBool>,
    recall_state: &MemoryRecallState,
) {
    let mut state = runtime.lock();
    let current = state
        .memory_recall_prefetch
        .as_ref()
        .is_some_and(|prefetch| Arc::ptr_eq(&prefetch.settled, prefetch_settled));
    if current {
        state.memory_recall_state = recall_state.clone();
    }
}

/// `prefetchProjectMemories`.
fn prefetch_project_memories(
    runtime: &AgentRuntime,
    mut input: PrefetchProjectMemoriesInput,
) -> Vec<PrefetchedMemory> {
    let Some(file_system) = runtime.lock().file_system_port.clone() else {
        return Vec::new();
    };
    let manifest = get_memory_recall_manifest(GetMemoryRecallManifestInput {
        file_system: file_system.as_ref(),
        root_dir: &input.root_dir,
        cancel: &input.abort_signal,
        state: &mut input.state,
    });
    write_back_recall_state(runtime, &input.prefetch_settled, &input.state);
    if manifest
        .iter()
        .all(|entry| input.recalled_paths_snapshot.contains(&entry.file_path))
    {
        return Vec::new();
    }

    let model = selector_model(Arc::clone(&input.model), runtime, &input.trace_context);
    let selection = run_memory_selector(RunMemorySelectorInput {
        model: model.as_ref(),
        query: &input.query,
        state: &mut input.state,
        cancel: &input.abort_signal,
        invocation: &ModelInvocationContext::default(),
    });
    write_back_recall_state(runtime, &input.prefetch_settled, &input.state);
    let entries = filter_memory_selections(FilterMemorySelectionsInput {
        manifest: &manifest,
        read_file_state: Some(&input.read_file_state_snapshot),
        recalled_paths: &input.recalled_paths_snapshot,
        selected_filenames: &selection.selected_memories,
    });
    let now_ms = (runtime.lock().now)();
    let memories = read_recalled_memories(ReadRecalledMemoriesInput {
        entries: &entries,
        file_system: file_system.as_ref(),
        now_ms,
        cancel: &input.abort_signal,
    });
    let entry_by_path: HashMap<&str, &MemoryManifestEntry> = entries
        .iter()
        .map(|entry| (entry.file_path.as_str(), entry))
        .collect();
    memories
        .into_iter()
        .filter_map(|memory| {
            let entry = (*entry_by_path.get(memory.file_path.as_str())?).clone();
            Some(PrefetchedMemory { entry, memory })
        })
        .collect()
}

/// `selectorModel`.
fn selector_model(
    model: Arc<dyn Model>,
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Arc<dyn Model> {
    let weak = runtime.weak();
    let refresh_model = Arc::clone(&model);
    let trace = trace_context.clone();
    with_model_invocation_context(
        model,
        Arc::new(move |request: &ModelRequest| {
            let mut metadata = Map::new();
            metadata.insert(
                "querySource".into(),
                Value::String("project_memory_recall".into()),
            );
            let refresh_runtime_headers_before_attempt = weak.upgrade().and_then(|runtime| {
                create_refresh_runtime_headers_before_model_attempt(
                    &runtime,
                    CreateRefreshRuntimeHeadersInput {
                        abort_signal: request.cancel.clone(),
                        model: refresh_model.as_ref(),
                        trace_context: trace.clone(),
                    },
                )
            });
            ModelInvocationContext {
                metadata: Some(metadata),
                model_call: Some(ModelApiCallObservation {
                    operation: Some(ModelApiOperation::ProjectMemoryRecall),
                    ..ModelApiCallObservation::default()
                }),
                refresh_runtime_headers_before_attempt,
                trace_context: Some(trace.clone()),
                ..ModelInvocationContext::default()
            }
        }),
    )
}

/// `hasRecalledEveryManifestEntry`.
pub fn has_recalled_every_manifest_entry(state: &MemoryRecallState) -> bool {
    state.manifest.as_ref().is_some_and(|manifest| {
        !manifest.is_empty()
            && manifest
                .iter()
                .all(|entry| state.recalled_paths.contains(&entry.file_path))
    })
}

/// `matchPrefetchedMemories`.
pub fn match_prefetched_memories(
    prefetched: &[PrefetchedMemory],
    eligible_entries: &[MemoryManifestEntry],
) -> Vec<RecalledMemory> {
    let mut by_filename: HashMap<&str, std::collections::VecDeque<&RecalledMemory>> =
        HashMap::new();
    for PrefetchedMemory { entry, memory } in prefetched {
        by_filename
            .entry(entry.filename.as_str())
            .or_default()
            .push_back(memory);
    }
    eligible_entries
        .iter()
        .filter_map(|entry| {
            by_filename
                .get_mut(entry.filename.as_str())
                .and_then(std::collections::VecDeque::pop_front)
                .cloned()
        })
        .collect()
}

/// `forwardTurnAbort`: cancels `abort_controller` when the turn is cancelled; the returned
/// closure detaches the forwarding.
pub fn forward_turn_abort(
    turn_abort_signal: &CancelToken,
    abort_controller: &CancelToken,
) -> DetachTurnAbort {
    if turn_abort_signal.is_cancelled() {
        if !abort_controller.is_cancelled() {
            let reason = turn_abort_signal
                .reason()
                .unwrap_or_else(|| CancelReason::Other(String::new()));
            abort_controller.cancel(reason);
        }
        return Arc::new(|| {});
    }
    let controller = abort_controller.clone();
    let guard: CancelGuard = turn_abort_signal.on_cancel(move |reason| {
        if !controller.is_cancelled() {
            controller.cancel(reason.clone());
        }
    });
    let guard = Mutex::new(Some(guard));
    Arc::new(move || {
        drop(guard.lock().unwrap_or_else(|p| p.into_inner()).take());
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(filename: &str) -> MemoryManifestEntry {
        MemoryManifestEntry {
            description: None,
            file_path: format!("/memory/{filename}"),
            filename: filename.to_string(),
            mtime_ms: 1.0,
            type_: None,
        }
    }

    fn memory(file_path: &str, content: &str) -> RecalledMemory {
        RecalledMemory {
            content: content.to_string(),
            file_path: file_path.to_string(),
            header: String::new(),
            limit: None,
            mtime_ms: 1.0,
            revision_id: None,
            size_bytes: 1,
        }
    }

    /// Probe `lanes/t6/run3_probe.ts` (rows `match`): `matchPrefetchedMemories` run as the
    /// original's text through `new Function`.
    #[test]
    fn matches_prefetched_memories_in_eligible_order() {
        let prefetched = vec![
            PrefetchedMemory {
                entry: entry("a.md"),
                memory: memory("/memory/a.md", "a1"),
            },
            PrefetchedMemory {
                entry: entry("b.md"),
                memory: memory("/memory/b.md", "b1"),
            },
            PrefetchedMemory {
                entry: entry("a.md"),
                memory: memory("/memory/a.md", "a2"),
            },
        ];
        let eligible = vec![
            entry("b.md"),
            entry("a.md"),
            entry("c.md"),
            entry("a.md"),
            entry("a.md"),
        ];
        let contents: Vec<String> = match_prefetched_memories(&prefetched, &eligible)
            .into_iter()
            .map(|memory| memory.content)
            .collect();
        assert_eq!(contents, ["b1", "a1", "a2"]);
    }

    /// Probe `lanes/t6/run3_probe.ts` (rows `every`).
    #[test]
    fn has_recalled_every_manifest_entry_needs_a_non_empty_manifest() {
        let mut state = MemoryRecallState::default();
        assert!(!has_recalled_every_manifest_entry(&state));
        state.manifest = Some(Vec::new());
        assert!(!has_recalled_every_manifest_entry(&state));
        state.manifest = Some(vec![entry("a.md"), entry("b.md")]);
        state.recalled_paths.insert("/memory/a.md".into());
        assert!(!has_recalled_every_manifest_entry(&state));
        state.recalled_paths.insert("/memory/b.md".into());
        assert!(has_recalled_every_manifest_entry(&state));
    }

    /// Probe `lanes/t6/run3_probe.ts` (rows `forward`): the original's `forwardTurnAbort` with
    /// `AbortController`s.
    #[test]
    fn forwards_and_detaches_the_turn_abort() {
        let turn = CancelToken::new();
        let controller = CancelToken::new();
        let detach = forward_turn_abort(&turn, &controller);
        turn.cancel(CancelReason::User);
        assert_eq!(controller.reason(), Some(CancelReason::User));

        let turn = CancelToken::new();
        let controller = CancelToken::new();
        let detach_second = forward_turn_abort(&turn, &controller);
        detach_second();
        turn.cancel(CancelReason::User);
        assert!(!controller.is_cancelled());
        detach();

        let turn = CancelToken::new();
        turn.cancel(CancelReason::Timeout);
        let controller = CancelToken::new();
        forward_turn_abort(&turn, &controller)();
        assert_eq!(controller.reason(), Some(CancelReason::Timeout));
    }
}
