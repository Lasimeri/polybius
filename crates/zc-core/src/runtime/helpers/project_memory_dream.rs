//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/project-memory-dream.ts` (252
//! lines): the project memory "Dream" (background consolidation) handler, its session selection
//! and the update notice it leaves for the next Main request.
//!
//! The whole file compiles (no gate). Deviations: `source: "dream"` is the one-variant enum
//! `ProjectMemoryUpdateSource`; the telemetry wrapper of `executeProjectMemoryDream` is not
//! ported (PORTING.md section 7); `run_project_memory_dream` returns `Result` (the original's
//! synchronous throw of the capture rejects its promise); the memory agent's tool call is
//! handed to `collect_dream_touched_paths` as a `ModelToolCall` built from the executable call
//! (`id`, `name`, `input`), as R-T8-11 fixes its parameter.

use zc_contracts::interfaces::session_store_port::SessionInfo;
use zc_contracts::interfaces::shared::SessionId;

use super::project_memory::is_main_memory_task_type;
use crate::runtime::deps::resolve_path;

/// `DREAM_MINIMUM_TRANSCRIPT_SESSIONS`.
pub const DREAM_MINIMUM_TRANSCRIPT_SESSIONS: usize = 5;
/// `DREAM_MAX_TURNS`.
pub const DREAM_MAX_TURNS: usize = 50;

/// `ProjectMemoryUpdate["source"]`: always `"dream"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectMemoryUpdateSource {
    /// `"dream"`.
    Dream,
}

/// `ProjectMemoryUpdate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMemoryUpdate {
    /// `inContextPaths`.
    pub in_context_paths: Vec<String>,
    /// `paths`.
    pub paths: Vec<String>,
    /// `source`.
    pub source: ProjectMemoryUpdateSource,
    /// `summary`.
    pub summary: String,
}

/// The input of `selectProjectDreamSessions`.
pub struct SelectProjectDreamSessionsInput<'a> {
    /// `currentSessionId`.
    pub current_session_id: &'a SessionId,
    /// `sessions`.
    pub sessions: &'a [SessionInfo],
    /// `workspacePath`.
    pub workspace_path: &'a str,
    /// `workspaceIdentity`.
    pub workspace_identity: Option<&'a str>,
}

/// `selectProjectDreamSessions`.
pub fn select_project_dream_sessions(
    input: SelectProjectDreamSessionsInput<'_>,
) -> Vec<SessionInfo> {
    let workspace_identity = input.workspace_identity.map(str::trim);
    let workspace_identity = workspace_identity.filter(|identity| !identity.is_empty());
    let workspace_path = if workspace_identity.is_some() {
        None
    } else {
        Some(resolve_path(&[input.workspace_path]))
    };

    input
        .sessions
        .iter()
        .filter(|session| {
            if &session.id == input.current_session_id {
                return false;
            }
            if !is_main_memory_task_type(Some(session.task_type)) {
                return false;
            }
            if let Some(workspace_identity) = workspace_identity {
                return session
                    .workspace_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == workspace_identity);
            }
            Some(resolve_path(&[session.directory.as_str()])) == workspace_path
        })
        .cloned()
        .collect()
}

/// `formatProjectMemoryUpdate`.
fn format_project_memory_update(update: &ProjectMemoryUpdate) -> String {
    let mut lines = vec![format!(
        "Background memory consolidation updated your memory directory: {}",
        update.summary
    )];
    if !update.paths.is_empty() {
        lines.push(format!("Files changed: {}", update.paths.join(", ")));
    }
    if !update.in_context_paths.is_empty() {
        lines.push(format!(
            "Your loaded copy of {} is now stale relative to disk \u{2014} Read it again if you need current contents.",
            update.in_context_paths.join(", ")
        ));
    }
    lines.push(
        "This is ambient context \u{2014} do not narrate it to the user unless they ask or it is directly relevant to their request."
            .to_string(),
    );
    lines.join("\n")
}

pub use on_dream::{consume_pending_project_memory_update, run_project_memory_dream};

mod on_dream {
    use std::collections::HashSet;
    use std::sync::Arc;

    use zc_contracts::interfaces::file_system_port::{
        FileSystemNodeKind, FileSystemOperationOptions, FileSystemStatRequest,
    };
    use zc_contracts::interfaces::session_store_port::ListSessionsInput;
    use zc_contracts::model::index::ModelToolCall;
    use zc_contracts::telemetry::index::ModelApiOperation;
    use zc_rt::CancelToken;

    use crate::tool::path_normalization::ToolPathPlatform;

    use crate::runtime::types::RuntimeError;
    use crate::system_reminder::source::SystemReminderSource;
    use crate::tool::executor::types::ToolExecuteOptions;

    use super::*;
    use crate::agent::message_history::{RuntimeAttachmentEntry, system_reminder_attachment_entry};
    use crate::memory::dream::{
        AcquireDreamLockInput, AutoDreamTimingDecision, BuildMemoryDreamPromptInput,
        CollectDreamTouchedPathsInput, EvaluateAutoDreamTimingInput,
        RestoreDreamLockAfterFailureInput, acquire_dream_lock, build_memory_dream_prompt,
        collect_dream_touched_paths, evaluate_auto_dream_timing, read_dream_last_consolidated_at,
        restore_dream_lock_after_failure,
    };
    use crate::memory::memory_agent_loop::{RunMemoryAgentLoopInput, run_memory_agent_loop};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::project_memory::resolve_enabled_project_memory_root;
    use crate::runtime::helpers::project_memory_agent::{
        CaptureProjectMemoryAgentContextInput, ProjectMemoryAgentContext,
        capture_project_memory_agent_context, create_project_memory_agent_tool_executor,
        prepare_project_memory_agent_request,
    };
    use crate::runtime::helpers::project_memory_recall::invalidate_project_memory_recall_paths;
    use crate::tool::read_file_state::find_latest_read_file_state;
    use zc_contracts::tracing::tracer::TraceContext;

    /// `runProjectMemoryDream(runtime, { traceContext })`: the product does not trigger it
    /// automatically. The original's capture throws synchronously out of the async function
    /// (a rejected promise): the `Result` carries it.
    pub fn run_project_memory_dream(
        runtime: &AgentRuntime,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError> {
        let (memory_root, is_remote_workspace, has_ports, has_model_io_dir) = {
            let state = runtime.lock();
            let Some(memory_root) =
                resolve_enabled_project_memory_root(&state.config, &state.workspace_root)
            else {
                return Ok(());
            };
            (
                memory_root,
                state.is_remote_workspace.clone(),
                state.session_store.is_some() && state.file_system_port.is_some(),
                state.model_io_dir.is_some(),
            )
        };
        if is_remote_workspace() {
            return Ok(());
        }
        if !has_ports {
            return Ok(());
        }
        if !has_model_io_dir {
            return Ok(());
        }

        let context = capture_project_memory_agent_context(
            runtime,
            CaptureProjectMemoryAgentContextInput {
                memory_root,
                model: None,
                operation: ModelApiOperation::ProjectMemoryDream,
                trace_context: trace_context.clone(),
            },
        )?;
        execute_project_memory_dream(runtime, &context);
        Ok(())
    }

    /// `consumePendingProjectMemoryUpdate`.
    pub fn consume_pending_project_memory_update(
        runtime: &AgentRuntime,
    ) -> Option<RuntimeAttachmentEntry> {
        let update = runtime.lock().pending_memory_update.take()?;
        Some(system_reminder_attachment_entry(
            SystemReminderSource::MemoryUpdate,
            format_project_memory_update(&update),
        ))
    }

    /// `executeProjectMemoryDream`.
    fn execute_project_memory_dream(runtime: &AgentRuntime, context: &ProjectMemoryAgentContext) {
        // PORTING.md section 7: the original's `agentTelemetry.detached(..).run(..)` wrapper and
        // its `setResultType` / `finishCompleted` / `finishFailed` calls are not ported.
        {
            let mut acquired_prior_mtime_ms: Option<i64> = None;
            let result = (|| -> Result<(), RuntimeError> {
                let (now, last_scan_at_ms) = {
                    let state = runtime.lock();
                    (state.now.clone(), state.memory_dream_last_scan_at_ms)
                };
                let now_ms = now();
                let last_consolidated_at_ms = read_dream_last_consolidated_at(&context.memory_root);
                let timing = evaluate_auto_dream_timing(EvaluateAutoDreamTimingInput {
                    last_consolidated_at_ms,
                    last_scan_at_ms,
                    now_ms,
                });
                if matches!(timing, AutoDreamTimingDecision::Skip { .. }) {
                    return Ok(());
                }

                runtime.lock().memory_dream_last_scan_at_ms = now_ms;
                let (session_store, current_session_id, workspace_identity) = {
                    let state = runtime.lock();
                    (
                        state.session_store.clone().expect("checked by the caller"),
                        state.session_id.clone(),
                        state
                            .config
                            .memory
                            .as_ref()
                            .and_then(|memory| memory.workspace_identity.clone()),
                    )
                };
                let all_sessions = session_store.list_sessions(&ListSessionsInput::default())?;
                let sessions = select_project_dream_sessions(SelectProjectDreamSessionsInput {
                    current_session_id: &current_session_id,
                    sessions: &all_sessions,
                    workspace_path: &context.workspace_root,
                    workspace_identity: workspace_identity.as_deref(),
                });
                let transcript_session_ids = recent_model_io_session_ids(
                    runtime,
                    &sessions,
                    context,
                    last_consolidated_at_ms,
                );
                if transcript_session_ids.len() < DREAM_MINIMUM_TRANSCRIPT_SESSIONS {
                    return Ok(());
                }

                let Some(prior_mtime_ms) = acquire_dream_lock(AcquireDreamLockInput {
                    memory_root: &context.memory_root,
                    now_ms: Some(now_ms),
                    pid: None,
                })?
                else {
                    return Ok(());
                };
                acquired_prior_mtime_ms = Some(prior_mtime_ms);

                let model_io_dir = runtime
                    .lock()
                    .model_io_dir
                    .clone()
                    .expect("checked by the caller");
                let prompt = build_memory_dream_prompt(BuildMemoryDreamPromptInput {
                    memory_root: &context.memory_root,
                    session_ids: &transcript_session_ids,
                    transcript_root: &model_io_dir,
                });
                let request = prepare_project_memory_agent_request(context, &prompt)?;
                let executor = create_project_memory_agent_tool_executor(runtime, context);
                let mut touched_paths: HashSet<String> = HashSet::new();

                run_memory_agent_loop(RunMemoryAgentLoopInput {
                    abort_signal: None,
                    execute_tool: &mut |tool_call, options| {
                        let model_tool_call = ModelToolCall {
                            id: tool_call.id.clone(),
                            name: tool_call.name.clone(),
                            input: tool_call.input.clone(),
                            provider_executed: None,
                        };
                        collect_dream_touched_paths(
                            &mut touched_paths,
                            CollectDreamTouchedPathsInput {
                                root_dir: &context.memory_root,
                                tool_call: &model_tool_call,
                                working_directory: &context.working_directory,
                                workspace_root: &context.workspace_root,
                            },
                        );
                        executor.execute(
                            tool_call,
                            Some(&ToolExecuteOptions {
                                signal: options.cancel,
                                trace_context: Some(context.trace_context.clone()),
                                ..ToolExecuteOptions::default()
                            }),
                        )
                    },
                    max_turns: DREAM_MAX_TURNS as i64,
                    request,
                    model: Arc::clone(&context.model),
                    root_dir: &context.memory_root,
                    working_directory: &context.working_directory,
                    workspace_root: &context.workspace_root,
                })?;

                let paths: Vec<String> = touched_paths.into_iter().collect();
                if !paths.is_empty() {
                    let update = create_project_memory_update(runtime, paths.clone());
                    runtime.lock().pending_memory_update = Some(update);
                    invalidate_project_memory_recall_paths(runtime, &paths);
                }
                Ok(())
            })();
            if result.is_err()
                && let Some(prior_mtime_ms) = acquired_prior_mtime_ms
            {
                // The Dream already failed; a failed lock restore changes nothing.
                let _ = restore_dream_lock_after_failure(RestoreDreamLockAfterFailureInput {
                    memory_root: &context.memory_root,
                    prior_mtime_ms,
                });
            }
        }
    }

    /// `recentModelIoSessionIds`.
    fn recent_model_io_session_ids(
        runtime: &AgentRuntime,
        sessions: &[SessionInfo],
        context: &ProjectMemoryAgentContext,
        last_consolidated_at_ms: i64,
    ) -> Vec<String> {
        let (file_system, model_io_dir) = {
            let state = runtime.lock();
            (
                state
                    .file_system_port
                    .clone()
                    .expect("checked by the caller"),
                state.model_io_dir.clone().expect("checked by the caller"),
            )
        };
        sessions
            .iter()
            .filter_map(|session| {
                let path = resolve_path(&[
                    model_io_dir.as_str(),
                    &format!("model-io-{}.jsonl", session.id.as_str()),
                ]);
                let result = file_system
                    .stat(
                        &FileSystemStatRequest {
                            path,
                            trace: Some(context.trace_context.clone()),
                        },
                        &FileSystemOperationOptions::default(),
                        &CancelToken::default(),
                    )
                    .ok()?;
                (result.kind == FileSystemNodeKind::File
                    && result
                        .mtime_ms
                        .is_some_and(|mtime| mtime > last_consolidated_at_ms as f64))
                .then(|| session.id.as_str().to_string())
            })
            .collect()
    }

    /// `createProjectMemoryUpdate`.
    fn create_project_memory_update(
        runtime: &AgentRuntime,
        paths: Vec<String>,
    ) -> ProjectMemoryUpdate {
        let state = runtime.lock();
        let read_file_state = state
            .read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let in_context_paths = paths
            .iter()
            .filter(|path| {
                std::path::Path::new(path.as_str())
                    .file_name()
                    .is_some_and(|name| name == "MEMORY.md")
                    || state
                        .memory_recall_state
                        .recalled_paths
                        .contains(path.as_str())
                    || find_latest_read_file_state(
                        Some(&read_file_state),
                        path,
                        ToolPathPlatform::default(),
                    )
                    .is_some()
            })
            .cloned()
            .collect();
        let summary = format!(
            "consolidated {} memory file{}",
            paths.len(),
            if paths.len() == 1 { "" } else { "s" }
        );
        ProjectMemoryUpdate {
            in_context_paths,
            paths,
            source: ProjectMemoryUpdateSource::Dream,
            summary,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const WORKSPACE_PATH: &str = "/workspace/project";

    fn session(id: &str, overrides: Value) -> SessionInfo {
        let mut base = json!({
            "id": id,
            "projectID": "proj_dream",
            "taskType": "interactive",
            "slug": id,
            "directory": WORKSPACE_PATH,
            "title": id,
            "version": "0.1.0",
            "time": {"created": 1, "updated": 1},
        });
        if let (Value::Object(base), Value::Object(overrides)) = (&mut base, overrides) {
            base.extend(overrides);
        }
        serde_json::from_value(base).expect("a session")
    }

    /// tests/runtime-memory-dream.test.ts, "Dream session selection".
    #[test]
    fn keeps_main_equivalent_sessions_from_the_current_workspace() {
        let identity = "remote:opaque";
        let sessions = vec![
            session("one", json!({"workspaceID": identity})),
            session("two", json!({"taskType": "fork", "workspaceID": identity})),
            session(
                "child",
                json!({"taskType": "subagent_child", "workspaceID": identity}),
            ),
            session("other", json!({"workspaceID": "remote:other"})),
            session("old", json!({"workspaceID": identity})),
            session("current", json!({"workspaceID": identity})),
        ];
        let current: SessionId = serde_json::from_value(json!("current")).expect("an id");
        let selected = select_project_dream_sessions(SelectProjectDreamSessionsInput {
            current_session_id: &current,
            sessions: &sessions,
            workspace_path: WORKSPACE_PATH,
            workspace_identity: Some(identity),
        });
        let ids: Vec<&str> = selected.iter().map(|session| session.id.as_str()).collect();
        assert_eq!(ids, ["one", "two", "old"]);
    }

    /// tests/fixtures/memory/memory-update.md and the one-file notice of
    /// tests/runtime-memory-dream.test.ts.
    #[test]
    fn formats_the_update_notice() {
        let update = ProjectMemoryUpdate {
            in_context_paths: vec!["<MEMORY_ROOT>/MEMORY.md".into()],
            paths: vec![
                "<MEMORY_ROOT>/release-tagging-policy.md".into(),
                "<MEMORY_ROOT>/MEMORY.md".into(),
            ],
            source: ProjectMemoryUpdateSource::Dream,
            summary: "consolidated 2 memory files".into(),
        };
        assert_eq!(
            format_project_memory_update(&update),
            "Background memory consolidation updated your memory directory: consolidated 2 memory files\n\
             Files changed: <MEMORY_ROOT>/release-tagging-policy.md, <MEMORY_ROOT>/MEMORY.md\n\
             Your loaded copy of <MEMORY_ROOT>/MEMORY.md is now stale relative to disk \u{2014} Read it again if you need current contents.\n\
             This is ambient context \u{2014} do not narrate it to the user unless they ask or it is directly relevant to their request."
        );
    }
}
