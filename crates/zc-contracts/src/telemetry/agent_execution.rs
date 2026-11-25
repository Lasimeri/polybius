//! Port of `apps/zcode-cli/packages/contracts/src/telemetry/agent-execution.ts`: the agent
//! execution telemetry vocabulary and span writer ports.
//!
//! The port sends no telemetry (docs/PORTING.md section 7); these are the types the runtime is
//! written against, so a no-op implementation can stand in. Differences from the TypeScript:
//! `AgentTelemetryScope.run<T>(execute)` is generic, which a trait object cannot be; it takes
//! `&mut dyn FnMut()` and callers capture their result in the closure. `error?: unknown`
//! parameters are `Option<&(dyn std::error::Error + Send + Sync)>`.

use serde::{Deserialize, Serialize};

use crate::compact::index::{CompactPhase, CompactTrigger};
use crate::interfaces::session_store_port::SyntheticUserMessageSource;

/// The telemetry schema version.
pub const TELEMETRY_SCHEMA_VERSION: i64 = 6;

/// The operation a span describes (`AgentTelemetryOperation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryOperation {
    /// `agent_step`.
    #[serde(rename = "agent_step")]
    AgentStep,
    /// `context_compaction`.
    #[serde(rename = "context_compaction")]
    ContextCompaction,
    /// `goal_completion_verification`.
    #[serde(rename = "goal_completion_verification")]
    GoalCompletionVerification,
    /// `goal_title_generation`.
    #[serde(rename = "goal_title_generation")]
    GoalTitleGeneration,
    /// `project_memory_extract`.
    #[serde(rename = "project_memory_extract")]
    ProjectMemoryExtract,
    /// `project_memory_dream`.
    #[serde(rename = "project_memory_dream")]
    ProjectMemoryDream,
    /// `project_memory_recall`.
    #[serde(rename = "project_memory_recall")]
    ProjectMemoryRecall,
    /// `read_session_context_extract`.
    #[serde(rename = "read_session_context_extract")]
    ReadSessionContextExtract,
    /// `read_session_context_synthesize`.
    #[serde(rename = "read_session_context_synthesize")]
    ReadSessionContextSynthesize,
    /// `session_title_generation`.
    #[serde(rename = "session_title_generation")]
    SessionTitleGeneration,
    /// `tool_internal_model_call`.
    #[serde(rename = "tool_internal_model_call")]
    ToolInternalModelCall,
    /// `web_fetch_processing`.
    #[serde(rename = "web_fetch_processing")]
    WebFetchProcessing,
    /// `web_search`.
    #[serde(rename = "web_search")]
    WebSearch,
    /// `workspace_git_commit_message`.
    #[serde(rename = "workspace_git_commit_message")]
    WorkspaceGitCommitMessage,
    /// `workspace_generate_text`.
    #[serde(rename = "workspace_generate_text")]
    WorkspaceGenerateText,
}

/// Who executes (`AgentTelemetryActorKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryActorKind {
    /// The main agent.
    #[serde(rename = "main")]
    Main,
    /// A subagent.
    #[serde(rename = "subagent")]
    Subagent,
    /// A workflow child.
    #[serde(rename = "workflow_child")]
    WorkflowChild,
}

/// Where the session was launched (`AgentTelemetryLaunchSurface`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryLaunchSurface {
    /// The desktop app.
    #[serde(rename = "desktop")]
    Desktop,
    /// The standalone CLI.
    #[serde(rename = "standalone_cli")]
    StandaloneCli,
    /// Web remote control.
    #[serde(rename = "web_remote")]
    WebRemote,
    /// An automation.
    #[serde(rename = "automation")]
    Automation,
    /// A chat bot.
    #[serde(rename = "bot")]
    Bot,
}

/// The literal `"user"` of [`AgentTelemetryInputSource`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryUserInput {
    /// `"user"`.
    #[serde(rename = "user")]
    User,
}

/// Where a turn's input came from (`AgentTelemetryInputSource`): the user or a synthetic source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentTelemetryInputSource {
    /// The user typed it.
    User(AgentTelemetryUserInput),
    /// The runtime injected it.
    Synthetic(SyntheticUserMessageSource),
}

/// Whether the user is known (`AgentTelemetryIdentityState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryIdentityState {
    /// Signed in.
    #[serde(rename = "authenticated")]
    Authenticated,
    /// Anonymous.
    #[serde(rename = "anonymous")]
    Anonymous,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// Where the runtime runs (`AgentTelemetryRuntimeSurface`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryRuntimeSurface {
    /// The standalone CLI.
    #[serde(rename = "standalone_cli")]
    StandaloneCli,
    /// The desktop's local host.
    #[serde(rename = "desktop_local_host")]
    DesktopLocalHost,
    /// A remote workspace host.
    #[serde(rename = "remote_workspace_host")]
    RemoteWorkspaceHost,
}

/// The class of a failure (`AgentTelemetryErrorCategory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryErrorCategory {
    /// Configuration.
    #[serde(rename = "configuration")]
    Configuration,
    /// Authentication.
    #[serde(rename = "authentication")]
    Authentication,
    /// Permission.
    #[serde(rename = "permission")]
    Permission,
    /// Rate limit.
    #[serde(rename = "rate_limit")]
    RateLimit,
    /// Timeout.
    #[serde(rename = "timeout")]
    Timeout,
    /// Network.
    #[serde(rename = "network")]
    Network,
    /// Provider.
    #[serde(rename = "provider")]
    Provider,
    /// Parse.
    #[serde(rename = "parse")]
    Parse,
    /// Cancelled.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// Internal.
    #[serde(rename = "internal")]
    Internal,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// Why work was cancelled (`AgentTelemetryCancellationReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryCancellationReason {
    /// The user.
    #[serde(rename = "user")]
    User,
    /// An abort signal.
    #[serde(rename = "abort_signal")]
    AbortSignal,
    /// A timeout.
    #[serde(rename = "timeout")]
    Timeout,
    /// Shutdown.
    #[serde(rename = "shutdown")]
    Shutdown,
    /// Superseded.
    #[serde(rename = "superseded")]
    Superseded,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// Why a span was abandoned (`AgentTelemetryAbandonReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryAbandonReason {
    /// No terminal call happened.
    #[serde(rename = "missing_terminal")]
    MissingTerminal,
    /// The session shut down.
    #[serde(rename = "session_shutdown")]
    SessionShutdown,
    /// The process shut down.
    #[serde(rename = "process_shutdown")]
    ProcessShutdown,
}

/// Who executes in which session (`AgentTelemetryExecutionContext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTelemetryExecutionContext {
    /// The actor.
    pub actor_kind: AgentTelemetryActorKind,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// Whether the user is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_state: Option<AgentTelemetryIdentityState>,
    /// Where the session was launched.
    pub launch_surface: AgentTelemetryLaunchSurface,
    /// The parent session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The parent turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_turn_id: Option<String>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The user subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_subject_id: Option<String>,
}

/// A causal reference that can be kept across async and process boundaries
/// (`AgentTelemetryCausation`). The SpanContext fields keep their OTel meaning; session and turn
/// serve only a controlled query projection when a link join is impossible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTelemetryCausation {
    /// Whether the span context came from another process.
    pub is_remote: bool,
    /// The span.
    pub span_id: String,
    /// The trace flags.
    pub trace_flags: i64,
    /// The trace.
    pub trace_id: String,
    /// The trace state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_state: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

/// A span that can run work in its context (`AgentTelemetryScope`).
pub trait AgentTelemetryScope: Send + Sync {
    /// The causal reference of this span.
    fn capture_causation(&self) -> Option<AgentTelemetryCausation>;
    /// Runs `execute` with this span current.
    fn run(&self, execute: &mut dyn FnMut());
}

/// How a turn span links to its cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTelemetryCausationMode {
    /// A child span.
    #[serde(rename = "child")]
    Child,
    /// A linked root span.
    #[serde(rename = "linked_root")]
    LinkedRoot,
}

/// The start of a turn span (`AgentTurnTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTurnTraceStart {
    /// Who executes.
    pub context: AgentTelemetryExecutionContext,
    /// The cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causation: Option<AgentTelemetryCausation>,
    /// How the cause links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causation_mode: Option<AgentTelemetryCausationMode>,
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_source: Option<AgentTelemetryInputSource>,
    /// The turn number.
    pub turn_number: i64,
}

/// The start of a step span (`AgentStepTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStepTraceStart {
    /// The step.
    pub step_id: String,
    /// The step index.
    pub step_index: i64,
}

/// The start of a tool span (`ToolTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolTraceStart {
    /// The registered tool name.
    pub registered_tool_name: String,
    /// The tool call.
    pub tool_call_id: String,
}

/// The class of a command (`CommandCategory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommandCategory {
    /// Shell builtins.
    #[serde(rename = "shell")]
    Shell,
    /// Git.
    #[serde(rename = "git")]
    Git,
    /// A package manager.
    #[serde(rename = "package_manager")]
    PackageManager,
    /// A build.
    #[serde(rename = "build")]
    Build,
    /// Tests.
    #[serde(rename = "test")]
    Test,
    /// File operations.
    #[serde(rename = "file")]
    File,
    /// Network.
    #[serde(rename = "network")]
    Network,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// The shell of a command (`CommandShellKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommandShellKind {
    /// bash.
    #[serde(rename = "bash")]
    Bash,
    /// zsh.
    #[serde(rename = "zsh")]
    Zsh,
    /// sh.
    #[serde(rename = "sh")]
    Sh,
    /// PowerShell.
    #[serde(rename = "powershell")]
    Powershell,
    /// cmd.
    #[serde(rename = "cmd")]
    Cmd,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// The start of a command span (`CommandTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandTraceStart {
    /// The command class.
    pub category: CommandCategory,
    /// The number of commands.
    pub command_count: i64,
    /// The sanitized name.
    pub safe_name: String,
    /// Whether it runs sandboxed.
    pub sandboxed: bool,
    /// The shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_kind: Option<CommandShellKind>,
}

/// Whether compaction streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompactionModelMode {
    /// Streaming.
    #[serde(rename = "streaming")]
    Streaming,
    /// Non-streaming.
    #[serde(rename = "non_streaming")]
    NonStreaming,
}

/// Where a compaction token count came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompactionTokenSource {
    /// An estimate.
    #[serde(rename = "estimate")]
    Estimate,
    /// The provider's usage.
    #[serde(rename = "provider_usage")]
    ProviderUsage,
}

/// The start of a compaction span (`CompactionTraceStart`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionTraceStart {
    /// The attempt limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<i64>,
    /// Whether the model streams.
    pub model_mode: CompactionModelMode,
    /// The outer attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_attempt: Option<i64>,
    /// The phase.
    pub phase: CompactPhase,
    /// The policy's context window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_context_window_tokens: Option<i64>,
    /// The logical call this compaction recovers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_from_logical_call_id: Option<String>,
    /// The threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_tokens: Option<i64>,
    /// Where the token count came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_source: Option<CompactionTokenSource>,
    /// The trigger.
    pub trigger: CompactTrigger,
    /// The step that triggered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triggering_step_index: Option<i64>,
}

/// How a detached operation runs (`DetachedExecutionKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetachedExecutionKind {
    /// In the foreground.
    #[serde(rename = "foreground")]
    Foreground,
    /// Queued.
    #[serde(rename = "queued")]
    Queued,
    /// In the background.
    #[serde(rename = "background")]
    Background,
}

/// What triggered a detached operation (`DetachedTrigger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetachedTrigger {
    /// The user.
    #[serde(rename = "user")]
    User,
    /// A turn.
    #[serde(rename = "turn")]
    Turn,
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
    /// A scheduler.
    #[serde(rename = "scheduler")]
    Scheduler,
    /// Recovery.
    #[serde(rename = "recovery")]
    Recovery,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// What a detached operation targets (`DetachedTargetKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetachedTargetKind {
    /// A session.
    #[serde(rename = "session")]
    Session,
    /// A goal.
    #[serde(rename = "goal")]
    Goal,
    /// A workspace.
    #[serde(rename = "workspace")]
    Workspace,
    /// Project memory.
    #[serde(rename = "project_memory")]
    ProjectMemory,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// The start of a detached operation span (`DetachedOperationTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedOperationTraceStart {
    /// The cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causation: Option<AgentTelemetryCausation>,
    /// Who executes.
    pub context: AgentTelemetryExecutionContext,
    /// How it runs.
    pub execution_kind: DetachedExecutionKind,
    /// The operation; never `agent_step` or `context_compaction`.
    pub operation: AgentTelemetryOperation,
    /// What triggered it.
    pub trigger: DetachedTrigger,
    /// The number of chunks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_count: Option<i64>,
    /// The chunk index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_index: Option<i64>,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<i64>,
    /// What it targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_kind: Option<DetachedTargetKind>,
}

/// Where a turn failed (`TurnFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnFailureStage {
    /// Setup.
    #[serde(rename = "setup")]
    Setup,
    /// The agent loop.
    #[serde(rename = "agent_loop")]
    AgentLoop,
    /// Finalization.
    #[serde(rename = "finalize")]
    Finalize,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// Where a step failed (`StepFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StepFailureStage {
    /// Preparation.
    #[serde(rename = "prepare")]
    Prepare,
    /// The model call.
    #[serde(rename = "model")]
    Model,
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
    /// The commit.
    #[serde(rename = "commit")]
    Commit,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// Where a tool call failed (`ToolFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolFailureStage {
    /// The tool lookup.
    #[serde(rename = "lookup")]
    Lookup,
    /// Input validation.
    #[serde(rename = "validation")]
    Validation,
    /// The permission gate.
    #[serde(rename = "permission")]
    Permission,
    /// A pre-tool hook.
    #[serde(rename = "pre_hook")]
    PreHook,
    /// The handler.
    #[serde(rename = "handler")]
    Handler,
    /// A post-tool hook.
    #[serde(rename = "post_hook")]
    PostHook,
    /// Serialization.
    #[serde(rename = "serialize")]
    Serialize,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// Where a command failed (`CommandFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommandFailureStage {
    /// Preparation.
    #[serde(rename = "prepare")]
    Prepare,
    /// Spawning.
    #[serde(rename = "spawn")]
    Spawn,
    /// Execution.
    #[serde(rename = "execute")]
    Execute,
    /// A timeout.
    #[serde(rename = "timeout")]
    Timeout,
    /// Collecting output.
    #[serde(rename = "collect_output")]
    CollectOutput,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// Where a compaction failed (`CompactionFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompactionFailureStage {
    /// Preparation.
    #[serde(rename = "prepare")]
    Prepare,
    /// The model call.
    #[serde(rename = "model")]
    Model,
    /// Parsing.
    #[serde(rename = "parse")]
    Parse,
    /// The commit.
    #[serde(rename = "commit")]
    Commit,
    /// The fallback.
    #[serde(rename = "fallback")]
    Fallback,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// Where a detached operation failed (`DetachedFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetachedFailureStage {
    /// Scheduling.
    #[serde(rename = "schedule")]
    Schedule,
    /// Execution.
    #[serde(rename = "execute")]
    Execute,
    /// The commit.
    #[serde(rename = "commit")]
    Commit,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// How a turn completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTurnResultType {
    /// An assistant message.
    #[serde(rename = "assistant_message")]
    AssistantMessage,
    /// A tool request.
    #[serde(rename = "tool_request")]
    ToolRequest,
    /// No output.
    #[serde(rename = "no_output")]
    NoOutput,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// How a step completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentStepTerminalReason {
    /// The model completed.
    #[serde(rename = "model_completed")]
    ModelCompleted,
    /// Tools were requested.
    #[serde(rename = "tool_requested")]
    ToolRequested,
    /// The turn completed.
    #[serde(rename = "turn_completed")]
    TurnCompleted,
    /// Compaction was requested.
    #[serde(rename = "compaction_requested")]
    CompactionRequested,
}

/// A permission decision as telemetry records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolPermissionTelemetryDecision {
    /// Granted.
    #[serde(rename = "granted")]
    Granted,
    /// Denied.
    #[serde(rename = "denied")]
    Denied,
    /// No permission was needed.
    #[serde(rename = "not_required")]
    NotRequired,
}

/// Why a tool call was denied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolDeniedReason {
    /// The user denied it.
    #[serde(rename = "user_denied")]
    UserDenied,
    /// A policy denied it.
    #[serde(rename = "policy_denied")]
    PolicyDenied,
    /// The tool is unavailable.
    #[serde(rename = "unavailable")]
    Unavailable,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// Why a command's termination was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommandTerminationReason {
    /// Cancelled.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// Timed out.
    #[serde(rename = "timeout")]
    Timeout,
    /// Shutdown.
    #[serde(rename = "shutdown")]
    Shutdown,
}

/// What a detached operation produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetachedResultType {
    /// Text.
    #[serde(rename = "text")]
    Text,
    /// A boolean.
    #[serde(rename = "boolean")]
    Boolean,
    /// Metadata.
    #[serde(rename = "metadata")]
    Metadata,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// An error handed to a span writer (`error?: unknown`).
pub type TelemetryError<'a> = Option<&'a (dyn std::error::Error + Send + Sync)>;

/// The writer of a turn span (`AgentTurnSpanWriter`).
pub trait AgentTurnSpanWriter: AgentTelemetryScope {
    /// The turn completed.
    fn finish_completed(&self, result_type: Option<AgentTurnResultType>);
    /// The turn failed.
    fn finish_failed(
        &self,
        stage: TurnFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The turn was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// The writer of a step span (`AgentStepSpanWriter`).
pub trait AgentStepSpanWriter: AgentTelemetryScope {
    /// The step completed.
    fn finish_completed(&self, terminal_reason: AgentStepTerminalReason);
    /// The step was discarded.
    fn finish_discarded(&self);
    /// The step failed.
    fn finish_failed(
        &self,
        stage: StepFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The step was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// The writer of a tool span (`ToolExecutionSpanWriter`).
pub trait ToolExecutionSpanWriter: AgentTelemetryScope {
    /// Permission was requested.
    fn mark_permission_requested(&self);
    /// The permission decision.
    fn set_permission_decision(&self, decision: ToolPermissionTelemetryDecision);
    /// Output bytes.
    fn set_output_bytes(&self, bytes: i64);
    /// Whether the output was truncated.
    fn set_output_truncated(&self, truncated: bool);
    /// Starts a command span.
    fn start_command(&self, input: &CommandTraceStart) -> Box<dyn CommandExecutionSpanWriter>;
    /// The tool completed.
    fn finish_completed(&self);
    /// The tool was denied.
    fn finish_denied(&self, reason: ToolDeniedReason);
    /// The tool failed.
    fn finish_failed(
        &self,
        stage: ToolFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The tool was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// The writer of a command span (`CommandExecutionSpanWriter`).
pub trait CommandExecutionSpanWriter: AgentTelemetryScope {
    /// The first output arrived.
    fn mark_first_output(&self);
    /// Termination was requested.
    fn mark_termination_requested(&self, reason: CommandTerminationReason);
    /// The exit code.
    fn set_exit_code(&self, exit_code: i64);
    /// The terminating signal.
    fn set_signal(&self, signal: &str);
    /// Output bytes.
    fn set_output_bytes(&self, bytes: i64);
    /// Whether the command timed out.
    fn set_timed_out(&self, timed_out: bool);
    /// The command completed.
    fn finish_completed(&self);
    /// The command failed.
    fn finish_failed(
        &self,
        stage: CommandFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The command was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
    /// The command moved to the background.
    fn finish_backgrounded(&self);
}

/// The writer of a compaction span (`ContextCompactionSpanWriter`).
pub trait ContextCompactionSpanWriter: AgentTelemetryScope {
    /// Input tokens.
    fn set_input_tokens(&self, tokens: i64);
    /// Output tokens.
    fn set_output_tokens(&self, tokens: i64);
    /// A fallback was selected.
    fn mark_fallback_selected(&self, reason: &str);
    /// The compaction completed.
    fn finish_completed(&self);
    /// The compaction was discarded.
    fn finish_discarded(&self);
    /// The compaction failed.
    fn finish_failed(
        &self,
        stage: CompactionFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The compaction was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// The writer of a detached operation span (`DetachedOperationSpanWriter`).
pub trait DetachedOperationSpanWriter: AgentTelemetryScope {
    /// What the operation produced.
    fn set_result_type(&self, result_type: DetachedResultType);
    /// The operation completed.
    fn finish_completed(&self);
    /// The operation failed.
    fn finish_failed(
        &self,
        stage: DetachedFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The operation was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// Starts agent execution spans (`AgentExecutionTelemetryPort`).
pub trait AgentExecutionTelemetryPort: Send + Sync {
    /// The causal reference of the current span.
    fn capture_causation(&self) -> Option<AgentTelemetryCausation>;
    /// Starts a compaction span.
    fn start_compaction(
        &self,
        input: &CompactionTraceStart,
    ) -> Box<dyn ContextCompactionSpanWriter>;
    /// Starts a detached operation span.
    fn start_detached_operation(
        &self,
        input: &DetachedOperationTraceStart,
    ) -> Box<dyn DetachedOperationSpanWriter>;
    /// Starts a step span.
    fn start_step(&self, input: &AgentStepTraceStart) -> Box<dyn AgentStepSpanWriter>;
    /// Starts a tool span.
    fn start_tool(&self, input: &ToolTraceStart) -> Box<dyn ToolExecutionSpanWriter>;
    /// Starts a turn span.
    fn start_turn(&self, input: &AgentTurnTraceStart) -> Box<dyn AgentTurnSpanWriter>;
    /// Abandons every open span of a session.
    fn abandon_session(&self, session_id: &str);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_source_is_user_or_synthetic() {
        let user: AgentTelemetryInputSource = serde_json::from_value(json!("user")).unwrap();
        assert_eq!(
            user,
            AgentTelemetryInputSource::User(AgentTelemetryUserInput::User)
        );
        let synthetic: AgentTelemetryInputSource =
            serde_json::from_value(json!("todo_reminder")).unwrap();
        assert_eq!(
            synthetic,
            AgentTelemetryInputSource::Synthetic(SyntheticUserMessageSource::TodoReminder)
        );
        assert_eq!(
            serde_json::to_value(synthetic).unwrap(),
            json!("todo_reminder")
        );
        assert!(serde_json::from_value::<AgentTelemetryInputSource>(json!("bogus")).is_err());
    }
}
