//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/project-memory-extraction.ts` (173
//! lines): schedules the background project memory Extraction after a turn and drains it on
//! close.
//!
//! Deviations:
//! - The TS interface extends both `MemoryExtractionSnapshot` and `ProjectMemoryAgentContext`,
//!   whose three path fields (`memoryRoot`, `workingDirectory`, `workspaceRoot`) are one field
//!   each in TS. Rust holds the two structs side by side; the paths of `extraction` are filled
//!   from `context` by `ProjectMemoryExtractionSnapshot::new`, so both copies are always equal.
//! - `captureProjectMemoryAgentContext` throws synchronously in the original out of
//!   `scheduleProjectMemoryExtraction`; here `schedule_project_memory_extraction` returns that
//!   `Err`.
//! - The agent telemetry wrapper of `executeProjectMemoryExtraction` is not ported (PORTING.md
//!   section 7, telemetry). `isAbortError(error)` reads the error's `name`.
//! - `drainMemoryExtractions` races the drain against a timer in the original; here the
//!   scheduler's `drain` takes the timeout itself.

/// `EXTRACTION_MAX_TURNS`.
pub const EXTRACTION_MAX_TURNS: usize = 5;
/// `EXTRACTION_DRAIN_TIMEOUT_MS`.
pub const EXTRACTION_DRAIN_TIMEOUT_MS: u64 = 60_000;

use std::sync::Arc;
use std::time::Duration;

use zc_contracts::interfaces::session_store_port::MessageWithParts;
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::model::model::Model;
use zc_contracts::rewind::index::{
    ActiveConversationBranchOptions, select_active_conversation_branch,
};
use zc_contracts::telemetry::index::ModelApiOperation;
use zc_contracts::tracing::tracer::TraceContext;

use crate::memory::extraction::{
    BuildMemoryExtractionPromptInput, MemoryExtractionExecutionInput,
    MemoryExtractionExecutionStatus, MemoryExtractionScheduler, MemoryExtractionSnapshot,
    MemoryExtractionSnapshotSource, build_memory_extraction_prompt,
    create_memory_extraction_scheduler,
};
use crate::memory::memory_agent_loop::{RunMemoryAgentLoopInput, run_memory_agent_loop};
use crate::memory::recall::manifest::{ScanMemoryManifestInput, scan_memory_manifest};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::project_memory::resolve_enabled_project_memory_root;
use crate::runtime::helpers::project_memory_agent::{
    CaptureProjectMemoryAgentContextInput, ProjectMemoryAgentContext,
    capture_project_memory_agent_context, create_project_memory_agent_tool_executor,
    prepare_project_memory_agent_request,
};
use crate::runtime::types::RuntimeError;
use crate::tool::executor::types::ToolExecuteOptions;

/// `ProjectMemoryExtractionSnapshot`: `MemoryExtractionSnapshot` and
/// `ProjectMemoryAgentContext` together (module text: the path fields).
#[derive(Clone)]
pub struct ProjectMemoryExtractionSnapshot {
    /// The fields of `MemoryExtractionSnapshot`.
    pub extraction: MemoryExtractionSnapshot,
    /// The fields of `ProjectMemoryAgentContext`.
    pub context: ProjectMemoryAgentContext,
}

impl ProjectMemoryExtractionSnapshot {
    /// The original's `{ ...snapshotBase, boundaryMessageId, durableMessages }`: the three
    /// paths of the extraction snapshot come from the context.
    pub fn new(
        context: ProjectMemoryAgentContext,
        boundary_message_id: MessageId,
        durable_messages: Vec<MessageWithParts>,
    ) -> Self {
        Self {
            extraction: MemoryExtractionSnapshot {
                boundary_message_id,
                durable_messages,
                memory_root: context.memory_root.clone(),
                working_directory: context.working_directory.clone(),
                workspace_root: context.workspace_root.clone(),
            },
            context,
        }
    }
}

impl MemoryExtractionSnapshotSource for ProjectMemoryExtractionSnapshot {
    fn memory_extraction_snapshot(&self) -> &MemoryExtractionSnapshot {
        &self.extraction
    }
}

/// `ProjectMemoryExtractionScheduler`.
pub type ProjectMemoryExtractionScheduler =
    MemoryExtractionScheduler<ProjectMemoryExtractionSnapshot>;

/// `isProjectMemoryEnabled`.
pub fn is_project_memory_enabled(runtime: &AgentRuntime) -> bool {
    let state = runtime.lock();
    resolve_enabled_project_memory_root(&state.config, &state.workspace_root).is_some()
}

/// The input of `scheduleProjectMemoryExtraction`.
pub struct ScheduleProjectMemoryExtractionInput {
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `scheduleProjectMemoryExtraction`.
pub fn schedule_project_memory_extraction(
    runtime: &AgentRuntime,
    input: ScheduleProjectMemoryExtractionInput,
) -> Result<(), RuntimeError> {
    let (memory_root, session_store) = {
        let state = runtime.lock();
        if state.shutting_down {
            return Ok(());
        }
        // headless only turns automatic Extraction off: return before any snapshot or file.
        if state
            .config
            .memory
            .as_ref()
            .and_then(|memory| memory.extraction_enabled)
            == Some(false)
        {
            return Ok(());
        }
        // A Bash cd only changes the execution cwd; the memory identity stays the session's
        // workspace root.
        let Some(memory_root) =
            resolve_enabled_project_memory_root(&state.config, &state.workspace_root)
        else {
            return Ok(());
        };
        if (state.is_remote_workspace)() {
            return Ok(());
        }
        let (Some(session_store), Some(_)) =
            (state.session_store.clone(), state.file_system_port.as_ref())
        else {
            return Ok(());
        };
        (memory_root, session_store)
    };

    let snapshot_base = capture_project_memory_agent_context(
        runtime,
        CaptureProjectMemoryAgentContextInput {
            memory_root,
            model: Some(input.model),
            operation: ModelApiOperation::ProjectMemoryExtract,
            trace_context: input.trace_context,
        },
    )?;
    let (snapshot_boundary_message_id, session_id) = {
        let state = runtime.lock();
        (
            state.latest_conversation_message_id.clone(),
            state.session_id.clone(),
        )
    };
    let Some(snapshot_boundary_message_id) = snapshot_boundary_message_id else {
        return Ok(());
    };
    let snapshot = move || -> Result<ProjectMemoryExtractionSnapshot, RuntimeError> {
        let messages = session_store.messages(&session_id)?;
        let scheduled_session = session_store.get_session(&session_id)?;
        let revert = scheduled_session
            .as_ref()
            .and_then(|session| session.revert.as_ref());
        let active_messages = select_active_conversation_branch(
            &messages,
            &|message: &MessageWithParts| message.info.id().as_str(),
            &ActiveConversationBranchOptions {
                branch_cut_after_message_id: revert
                    .and_then(|revert| revert.branch_cut_after_message_id.clone()),
                rewind_created_message_id: revert
                    .and_then(|revert| revert.created_message_id.clone()),
                rewind_kept_message_ids: revert.and_then(|revert| revert.kept_message_ids.clone()),
                rewind_target_message_id: revert
                    .and_then(|revert| revert.target_message_id.clone()),
            },
        );
        let Some(boundary_index) = active_messages
            .iter()
            .position(|message| message.info.id() == &snapshot_boundary_message_id)
        else {
            return Err(RuntimeError::new(
                "Extraction boundary is missing from the scheduled active branch",
            ));
        };
        Ok(ProjectMemoryExtractionSnapshot::new(
            snapshot_base,
            snapshot_boundary_message_id,
            active_messages[..=boundary_index].to_vec(),
        ))
    };

    let scheduler = {
        let weak = runtime.weak();
        let mut state = runtime.lock();
        state
            .memory_extraction_scheduler
            .get_or_insert_with(|| {
                create_memory_extraction_scheduler(move |extraction| match weak.upgrade() {
                    Some(runtime) => execute_project_memory_extraction(&runtime, extraction),
                    None => MemoryExtractionExecutionStatus::Aborted,
                })
            })
            .clone()
    };
    scheduler.schedule(Box::new(snapshot));
    Ok(())
}

/// `drainMemoryExtractions(timeoutMs = EXTRACTION_DRAIN_TIMEOUT_MS)`: `None` is the absent
/// argument (the default [`EXTRACTION_DRAIN_TIMEOUT_MS`]), `Some(None)` the original's `null`
/// (waits without a timeout), `Some(Some(ms))` a timeout (a negative one fires at once, as
/// `setTimeout` does).
pub fn drain_memory_extractions(runtime: &AgentRuntime, timeout_ms: Option<Option<i64>>) {
    let timeout_ms = match timeout_ms {
        None => Some(EXTRACTION_DRAIN_TIMEOUT_MS),
        Some(timeout_ms) => timeout_ms.map(|ms| u64::try_from(ms).unwrap_or(0)),
    };
    let Some(scheduler) = runtime.lock().memory_extraction_scheduler.clone() else {
        return;
    };
    // A benchmark waits for the natural end; a normal session close keeps the bounded wait.
    let Some(timeout_ms) = timeout_ms else {
        scheduler.drain(None);
        return;
    };
    scheduler.drain(Some(Duration::from_millis(timeout_ms)));
}

/// `executeProjectMemoryExtraction`.
fn execute_project_memory_extraction(
    runtime: &AgentRuntime,
    input: MemoryExtractionExecutionInput<ProjectMemoryExtractionSnapshot>,
) -> MemoryExtractionExecutionStatus {
    let context = &input.snapshot.context;
    let result = (|| -> Result<MemoryExtractionExecutionStatus, RuntimeError> {
        let Some(file_system) = runtime.lock().file_system_port.clone() else {
            return Err(RuntimeError::new("fileSystemPort is not available"));
        };
        let manifest = scan_memory_manifest(ScanMemoryManifestInput {
            file_system: file_system.as_ref(),
            root_dir: &context.memory_root,
            cancel: &input.abort_signal,
        });
        if input.abort_signal.is_cancelled() {
            return Ok(MemoryExtractionExecutionStatus::Aborted);
        }
        let prompt = build_memory_extraction_prompt(BuildMemoryExtractionPromptInput {
            manifest: &manifest,
            message_count: input.message_count,
        });
        let request = prepare_project_memory_agent_request(context, &prompt)?;
        let executor = create_project_memory_agent_tool_executor(runtime, context);

        run_memory_agent_loop(RunMemoryAgentLoopInput {
            abort_signal: Some(input.abort_signal.clone()),
            execute_tool: &mut |tool_call, options| {
                executor.execute(
                    tool_call,
                    Some(&ToolExecuteOptions {
                        signal: options.cancel,
                        trace_context: Some(context.trace_context.clone()),
                        ..ToolExecuteOptions::default()
                    }),
                )
            },
            max_turns: EXTRACTION_MAX_TURNS as i64,
            request,
            model: Arc::clone(&context.model),
            root_dir: &context.memory_root,
            working_directory: &context.working_directory,
            workspace_root: &context.workspace_root,
        })?;
        Ok(MemoryExtractionExecutionStatus::Success)
    })();
    match result {
        Ok(status) => status,
        Err(error) => {
            if input.abort_signal.is_cancelled() || is_abort_error(&error) {
                return MemoryExtractionExecutionStatus::Aborted;
            }
            MemoryExtractionExecutionStatus::Error
        }
    }
}

/// `isAbortError`.
fn is_abort_error(error: &RuntimeError) -> bool {
    error.name() == "AbortError"
}
