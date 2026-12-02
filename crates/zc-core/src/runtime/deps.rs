//! Port of `apps/zcode-cli/packages/core/src/runtime/deps.ts` (323 lines): the runtime's
//! dependency hub, re-exporting what the runtime files use from `@zcode/contracts` and from
//! the rest of core, plus three trace helpers.
//!
//! Differences from the TypeScript: `basename`, `join` and `resolve` of `node:path` have no
//! Rust source to re-export, so this file holds their POSIX behaviour ([`basename`],
//! [`join`], [`resolve_path`]); the contracts' items are re-exported from the contracts'
//! barrel (`zc_contracts::*`).
//!
//! Not re-exported yet (the source file is not ported; the owner is named): from agent/
//! (lane t3) `ToolCall`, `TurnAttachment`, `TurnState`, `activeSessionMessages`,
//! `hydrateMessageHistoryFromSession`, `SessionHistoryHydrationResult`,
//! `countContextPrefixMessages`, `MessageHistoryImpl`, `MessageHistory`, `TurnMachineImpl`;
//! from hooks/ (lane t3) `createConfiguredHookRunner`, `createInMemoryHookRunner`,
//! `createSessionMailboxHookRegistrations`, `HookRunner`, `HookRunResult`; from tool/ (lane
//! t3) `ToolDependency`, `ToolSchedule`, `defaultScheduler`, `ToolScheduler`,
//! `createToolExecutor`, `createToolRegistry`, `registerBuiltInTools`, `ToolExecutor`,
//! `ToolRegistry`; from permission/broker.ts (lane t3) `createDenyPermissionBroker`; from
//! context/index.ts (lane t3) `createContextBuilder`, `estimateTokens`,
//! `ContextBuilderConfig`; from compact/microcompact.ts (not ported, see compact/index.rs)
//! `maybeLocalMicrocompactMessages`, `buildDefaultMicrocompactThreshold`,
//! `LocalMicrocompactPolicyConfig`; from subagent/index.ts (lane t3) the subagent barrel.
//! Request R-T5-1 in lanes/t5/REQUESTS.md.
//!
//! Not re-exported by rule: `getCurrentTraceContext`, `getCurrentModelInvocationContext`,
//! `runWithContextAsync`, `runWithModelInvocationContext` (`AsyncLocalStorage`, which
//! PORTING.md section 5 replaces with explicit context parameters; zc-contracts has no such
//! items). `hydrateReadFileStateFromSession` is the ported `hydrate_read_file_state` (its
//! caller selects the messages, see agent/read_file_state_hydrator.rs), re-exported under the
//! original's name.

use zc_contracts::logging::logger::LogContext;
use zc_contracts::tracing::tracer::{
    CreateChildTraceContextOptions,
    create_child_trace_context as create_contract_child_trace_context,
    trace_context_to_log_context as contract_trace_context_to_log_context,
};
use zc_json::value::Value;

/// `basename(path)` of `node:path` (POSIX, no extension argument): the last segment, trailing
/// separators ignored.
pub fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed.rfind('/') {
        Some(index) => trimmed[index + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// `normalizeString` of `node:path` (POSIX): resolves `.` and `..` segments and collapses
/// separators; `..` above the start is kept only for a relative path.
fn normalize_segments(path: &str, allow_above_root: bool) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.last().is_some_and(|last| *last != "..") {
                    segments.pop();
                } else if allow_above_root {
                    segments.push("..");
                }
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

/// `normalize(path)` of `node:path` (POSIX).
fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let is_absolute = path.starts_with('/');
    let trailing_separator = path.ends_with('/');
    let mut normalized = normalize_segments(path, !is_absolute);
    if normalized.is_empty() {
        if is_absolute {
            return "/".to_string();
        }
        return if trailing_separator {
            "./".to_string()
        } else {
            ".".to_string()
        };
    }
    if trailing_separator {
        normalized.push('/');
    }
    if is_absolute {
        format!("/{normalized}")
    } else {
        normalized
    }
}

/// `join(...paths)` of `node:path` (POSIX): the non-empty segments joined with `/`, then
/// normalized; `"."` when nothing is left.
pub fn join(paths: &[&str]) -> String {
    let joined = paths
        .iter()
        .filter(|segment| !segment.is_empty())
        .copied()
        .collect::<Vec<&str>>()
        .join("/");
    if joined.is_empty() {
        return ".".to_string();
    }
    normalize(&joined)
}

/// `resolve(...paths)` of `node:path` (POSIX): from the right until a path is absolute, the
/// process's working directory in front when none is, normalized, without a trailing
/// separator except for the root.
pub fn resolve_path(paths: &[&str]) -> String {
    let mut resolved = String::new();
    let mut resolved_absolute = false;
    for segment in paths.iter().rev() {
        if segment.is_empty() {
            continue;
        }
        resolved = if resolved.is_empty() {
            (*segment).to_string()
        } else {
            format!("{segment}/{resolved}")
        };
        if segment.starts_with('/') {
            resolved_absolute = true;
            break;
        }
    }
    if !resolved_absolute {
        let cwd = std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/".to_string());
        resolved = if resolved.is_empty() {
            cwd
        } else {
            format!("{cwd}/{resolved}")
        };
    }
    let normalized = normalize_segments(&resolved, false);
    format!("/{normalized}")
}

/// `createQueryId()`: `query_<uuid v4>`.
pub fn create_query_id() -> QueryId {
    format!("query_{}", zc_libs::ids::uuid_v4())
}

/// `createChildTraceContext(parent, options)`: the contracts' child trace whose query id is
/// the option's or else the parent's.
pub fn create_child_trace_context(
    parent: &TraceContext,
    options: CreateChildTraceContextOptions,
) -> TraceContext {
    let query_id = options.query_id.clone().or_else(|| parent.query_id.clone());
    let child = create_contract_child_trace_context(parent, options);
    TraceContext { query_id, ..child }
}

/// `traceContextToLogContext(context)`: the contracts' log context with `queryId` set from
/// the trace (removed when the trace has none, as the original's spread of `undefined`).
pub fn trace_context_to_log_context(context: &TraceContext) -> LogContext {
    let mut log_context = contract_trace_context_to_log_context(context);
    match &context.query_id {
        Some(query_id) => {
            log_context
                .extra
                .insert("queryId".to_string(), Value::String(query_id.clone()));
        }
        None => {
            log_context.extra.remove("queryId");
        }
    }
    log_context
}

pub use zc_contracts::{
    COMPLETED_TOOL_PART_METADATA_SCHEMA_VERSION, CompactPhase, CompactReason,
    CompactTimelineDisplay, CompactTimelineStatus, CompactTrigger, CoreErrorType, EventReducer,
    GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE, HookEventName,
    MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE_ERROR_CODE,
    MEDIA_BUDGET_CURRENT_IMAGE_TOO_LARGE_ERROR_CODE,
    MEDIA_BUDGET_CURRENT_VIDEO_TOO_LARGE_ERROR_CODE, ModelErrorCode, READ_IMAGE_MAX_BASE64_BYTES,
    READ_IMAGE_TARGET_BYTES, READ_VIDEO_MAX_INPUT_BYTES, RewindScope, RewindStrategy,
    SESSION_ENTRY_BASH_SHELL_SELECTION, SESSION_ENTRY_MODEL_SELECTION,
    SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION, SESSION_ENTRY_USER_INPUT_AUTO_RESOLUTION,
    SESSION_ENTRY_WORKSPACE_CHECKPOINT, SESSION_ENTRY_WORKSPACE_FILE_REWIND,
    STREAM_RECOVERY_DISCARDED_ERROR_NAME, STREAM_RECOVERY_DISCARDED_FINISH, SessionEventType,
    VIDEO_INPUT_MAX_BYTES, create_core_error, create_message_id,
    create_model_usage_summary_from_events, create_part_id, create_project_id,
    create_root_trace_context, create_session_event, create_session_id, create_tool_call_id,
    create_turn_id, create_unsupported_model_input_media_text, escape_goal_prompt_text,
    evaluate_rewind_target, fail_open_goal_completion_verification,
    failed_goal_completion_verification, format_goal_completion_verification_failure_prompt,
    format_goal_completion_verification_passed_content, format_goal_completion_verification_prompt,
    format_goal_continuation_prompt, format_goal_state_for_model, format_local_iso_date,
    format_todo_state_for_model, get_model_usage_total_tokens,
    get_unsupported_model_input_media_kind, is_core_error, is_file_system_port_error,
    is_provider_visible_model_input_media_block, is_provider_visible_pdf_model_input_block,
    is_provider_visible_video_model_input_block, model_message_content_to_text,
    parse_checkpoint_created_payload, parse_compact_boundary_payload,
    parse_goal_completion_verification_text, parse_rewind_triggered_payload,
    parse_workspace_checkpoint_artifact, select_active_conversation_branch,
};

pub use zc_contracts::{
    AttachmentStorageMetadata, AutomationPort, BackgroundExecutionSnapshot,
    BackgroundTaskCancelResult, BackgroundTaskInfo, BackgroundTaskInfoStatus, BrowserControlPort,
    CheckpointCreatedPayload, CollaborationMode, CompactBoundaryPayload, CompactPreservedSegment,
    CompactTimelinePayload, CompletedToolPartMetadata, ContextSourcePort, ContextSourceSnapshot,
    DiffHunk, DynamicWorkflowRunPort, DynamicWorkflowRunProgressPayload,
    DynamicWorkflowSnippetPort, EmbeddedSearchBackend, ExecutionPort, ExecutionShellSelection,
    FilePartSource, FileSystemPort, GoalCompletionVerificationOutput, GoalStatus,
    HooksRuntimeConfig, HttpClientPort, ImageProcessorPort, InteractionRequestOrigin, Logger,
    McpConnectionSnapshot, McpPort, McpServerConfig, MessageAnchorOrigin, MessageId, MessageInfo,
    MessagePart, MessageProjectionAnchor, MessageSemantics, MessageVisibility, MessageWithParts,
    Model, ModelAnomalyGuardConfig, ModelCatalogPort, ModelEvent, ModelInputFormat,
    ModelInputMessage, ModelInvocationContext, ModelMessageContent, ModelMessageContentBlock,
    ModelNetworkStatusEvent, ModelOptions, ModelProperties, ModelReasoningContentBlock,
    ModelRequest, ModelRequestAdmission, ModelSelection, ModelSelectionOrigin, ModelStatusSink,
    ModelStreamEvent, ModelStreamRecoveryStatus, ModelStreamingPayload, ModelToolCall,
    ModelToolContract, ModelToolSideEffectScope, ModelUsage, ModelUsageSummary,
    ModelVideoContentBlock, OffPeakPort, PartId, PdfDocumentPort, PendingSteerInputInfo,
    PendingTurnInput, PermissionBrokerPort, PermissionBrokerRequest,
    PermissionBrokerRequestOptions, PermissionBrokerResult, PermissionUpdate, ProjectId, QueryId,
    RewindTargetEvaluation, SavedWorkflowScope, SessionEntryInfo, SessionEvent, SessionEventSink,
    SessionEventStorePort, SessionGoal, SessionId, SessionInfo, SessionMailboxEnvelope,
    SessionMailboxPort, SessionModeChangedPayload, SessionModePort, SessionProjection,
    SessionStorePort, SessionTaskType, SessionTitleSource, SkillContent, SkillLoadOutcome,
    SkillOperationOptions, SkillPort, StreamRecoveryAnchorPayload, StreamingToolExecutionTiming,
    StreamingToolLedgerPayload, StreamingToolLedgerStatus, SubagentPort, SubagentTaskSnapshot,
    SyntheticUserMessageSource, TargetChangedPayload, TargetCompletionVerificationPayload,
    TimelinePart, TimelinePartDraft, TodoItem, TokenUsageInfo, ToolArtifactStorePort, ToolCallId,
    TopicResourcePort, TraceContext, TraceId, TurnAttachmentMeta, TurnExecutionKind,
    TurnFileChangeSummary, TurnId, TurnInputIntentMetadata, TurnSteerInput, TurnSteerRejectReason,
    TurnSteerResult, TurnSteerSource, UserInputAutoResolutionUpdatedPayload, WorkflowEscalatePort,
    WorkflowLaunchMeta, WorkflowPort, WorkflowSubmitPort, WorkspaceCheckpointArtifact,
};

pub use crate::agent::read_file_state_hydrator::{
    ReadFileStateHydrationResult, hydrate_read_file_state as hydrate_read_file_state_from_session,
};
pub use crate::compact::index::{
    AutoCompactPolicyConfig, AutoCompactTokenOverride, COMPACT_PROMPT_TOO_LONG_RETRY_MARKER,
    COMPACT_PROMPT_TOO_LONG_USER_MESSAGE, DEFAULT_COMPACT_CONTEXT_WINDOW,
    MAX_COMPACT_PROMPT_TOO_LONG_RETRIES, MAX_OUTPUT_TOKENS_FOR_SUMMARY, build_compact_prompt,
    build_compact_summary_message, build_manual_compact_boundary, create_compact_boundary_id,
    estimate_message_tokens, format_compact_summary, get_auto_compact_threshold,
    get_messages_to_summarize, get_usage_total_tokens, has_enough_messages_to_compact,
    should_auto_compact,
};
pub use crate::context::builder::ContextBuilder;
pub use crate::context::types::{ContextBuildResult, OutputStylePromptConfig};
pub use crate::permission::service::{PermissionService, default_permission_config};
pub use crate::tool::types::{
    ExecutableToolCall, ReadFileStateEntry, ReadFileStateMap, ToolExecutionResult,
};
pub use zc_contracts::{EnvInfo, ProjectContext, UserInstructionsOptions};

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by `lanes/t5/foundation_probe.ts` (section `path`): what `node:path` answers.
    #[test]
    fn the_path_helpers_answer_as_node_path_does() {
        let basenames = [
            ("/a/b/c.txt", "c.txt"),
            ("/a/b/", "b"),
            ("c", "c"),
            ("/", ""),
            ("", ""),
        ];
        for (input, expected) in basenames {
            assert_eq!(basename(input), expected, "basename({input:?})");
        }
        let joins: [(&[&str], &str); 7] = [
            (&["/a", "b", "c"], "/a/b/c"),
            (&["/a/", "/b/"], "/a/b/"),
            (&["a", "..", ".."], ".."),
            (&["", ""], "."),
            (&["/a", "../../x"], "/x"),
            (&["a/./b", "c//d"], "a/b/c/d"),
            (&["./"], "./"),
        ];
        for (input, expected) in joins {
            assert_eq!(join(input), expected, "join({input:?})");
        }
        let resolves: [(&[&str], &str); 4] = [
            (&["/a/b", "c"], "/a/b/c"),
            (&["/a/b", "/x", "y/"], "/x/y"),
            (&["/a", "..", ".."], "/"),
            (&["/a/b/./c/../d"], "/a/b/d"),
        ];
        for (input, expected) in resolves {
            assert_eq!(resolve_path(input), expected, "resolve({input:?})");
        }
    }

    /// Pinned by `lanes/t5/foundation_probe.ts` (lines `trace.*`). The original's log context
    /// prints `{"traceId","queryId","spanId"}`; the contracts' `LogContext` struct keeps its
    /// typed keys first, so `queryId` (an extra key) serializes after `spanId`: log output
    /// only, never model-visible.
    #[test]
    fn a_child_trace_keeps_the_query_id_of_its_parent_unless_given() {
        let parent = TraceContext {
            query_id: Some("query_parent".into()),
            span_id: Some("span_parent".into()),
            ..TraceContext::new("trace_1")
        };
        let child = create_child_trace_context(&parent, CreateChildTraceContextOptions::default());
        assert_eq!(child.trace_id, "trace_1");
        assert_eq!(child.query_id.as_deref(), Some("query_parent"));
        assert_eq!(child.parent_span_id.as_deref(), Some("span_parent"));
        let own = create_child_trace_context(
            &parent,
            CreateChildTraceContextOptions {
                query_id: Some("query_own".into()),
                ..CreateChildTraceContextOptions::default()
            },
        );
        assert_eq!(own.query_id.as_deref(), Some("query_own"));
        let log = trace_context_to_log_context(&parent);
        assert_eq!(log.trace_id.as_deref(), Some("trace_1"));
        assert_eq!(
            log.extra.get("queryId"),
            Some(&Value::String("query_parent".into()))
        );
        let bare = trace_context_to_log_context(&TraceContext::new("trace_2"));
        assert_eq!(bare.extra.get("queryId"), None);
        assert!(create_query_id().starts_with("query_"));
        assert_eq!(create_query_id().len(), "query_".len() + 36);
    }
}
