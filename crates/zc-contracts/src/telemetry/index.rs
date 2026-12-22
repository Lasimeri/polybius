//! Port of `apps/zcode-cli/packages/contracts/src/telemetry/index.ts`: the model API call
//! classification and the model execution telemetry ports.
//!
//! The port sends no telemetry (docs/PORTING.md section 7); the classification types are still
//! part of the model protocol (`modelCall` on requests and status events). Differences from the
//! TypeScript: the discriminated `callCause` / `attemptCause` intersections are enums flattened
//! into their structs; `crypto.randomUUID()` is `crate::events::session_events::random_uuid`.

use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};

pub use super::agent_execution::*;
use crate::model::index::{
    ModelId, ModelProviderId, ModelRequestObservation, ModelStatusSink, ModelTransportKind,
};

/// The model API operation of a call (`ModelApiOperation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelApiOperation {
    /// `agent_step`.
    #[serde(rename = "agent_step")]
    AgentStep,
    /// `context_compaction`.
    #[serde(rename = "context_compaction")]
    ContextCompaction,
    /// `goal_title_generation`.
    #[serde(rename = "goal_title_generation")]
    GoalTitle,
    /// `goal_completion_verification`.
    #[serde(rename = "goal_completion_verification")]
    GoalVerification,
    /// `workspace_git_commit_message`.
    #[serde(rename = "workspace_git_commit_message")]
    GitCommitMessage,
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
    SessionTitle,
    /// `tool_internal_model_call`.
    #[serde(rename = "tool_internal_model_call")]
    ToolInternalModelCall,
    /// `web_fetch_processing`.
    #[serde(rename = "web_fetch_processing")]
    WebFetch,
    /// `web_search`.
    #[serde(rename = "web_search")]
    WebSearch,
    /// `workspace_generate_text`.
    #[serde(rename = "workspace_generate_text")]
    WorkspaceGenerateText,
}

/// The agent telemetry operation of a model API operation (`mapModelApiOperationToAgentOperation`;
/// the two vocabularies have the same values).
pub fn map_model_api_operation_to_agent_operation(
    operation: ModelApiOperation,
) -> AgentTelemetryOperation {
    match operation {
        ModelApiOperation::AgentStep => AgentTelemetryOperation::AgentStep,
        ModelApiOperation::ContextCompaction => AgentTelemetryOperation::ContextCompaction,
        ModelApiOperation::GoalTitle => AgentTelemetryOperation::GoalTitleGeneration,
        ModelApiOperation::GoalVerification => AgentTelemetryOperation::GoalCompletionVerification,
        ModelApiOperation::GitCommitMessage => AgentTelemetryOperation::WorkspaceGitCommitMessage,
        ModelApiOperation::ProjectMemoryExtract => AgentTelemetryOperation::ProjectMemoryExtract,
        ModelApiOperation::ProjectMemoryDream => AgentTelemetryOperation::ProjectMemoryDream,
        ModelApiOperation::ProjectMemoryRecall => AgentTelemetryOperation::ProjectMemoryRecall,
        ModelApiOperation::ReadSessionContextExtract => {
            AgentTelemetryOperation::ReadSessionContextExtract
        }
        ModelApiOperation::ReadSessionContextSynthesize => {
            AgentTelemetryOperation::ReadSessionContextSynthesize
        }
        ModelApiOperation::SessionTitle => AgentTelemetryOperation::SessionTitleGeneration,
        ModelApiOperation::ToolInternalModelCall => AgentTelemetryOperation::ToolInternalModelCall,
        ModelApiOperation::WebFetch => AgentTelemetryOperation::WebFetchProcessing,
        ModelApiOperation::WebSearch => AgentTelemetryOperation::WebSearch,
        ModelApiOperation::WorkspaceGenerateText => AgentTelemetryOperation::WorkspaceGenerateText,
    }
}

/// Who makes a model call (`ModelApiActorKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelApiActorKind {
    /// The main agent.
    #[serde(rename = "main")]
    MainAgent,
    /// A subagent.
    #[serde(rename = "subagent")]
    Subagent,
    /// A workflow child.
    #[serde(rename = "workflow_child")]
    WorkflowChild,
    /// The system.
    #[serde(rename = "system")]
    System,
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
}

/// Why a logical call happens (`ModelApiCallCause`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelApiCallCause {
    /// The first call.
    #[serde(rename = "initial")]
    Initial,
    /// A continuation.
    #[serde(rename = "continuation")]
    Continuation,
    /// A fallback replacement.
    #[serde(rename = "fallback_replacement")]
    FallbackReplacement,
    /// A recovery.
    #[serde(rename = "recovery")]
    Recovery,
}

/// Where the runtime runs (`ModelApiRuntimeSurface`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelApiRuntimeSurface {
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

/// Where a model API call failed (`ModelApiErrorPhase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelApiErrorPhase {
    /// Preparation.
    #[serde(rename = "prepare")]
    Prepare,
    /// Configuration.
    #[serde(rename = "configuration")]
    Configuration,
    /// Connecting.
    #[serde(rename = "connect")]
    Connect,
    /// The response.
    #[serde(rename = "response")]
    Response,
    /// The stream.
    #[serde(rename = "stream")]
    Stream,
    /// Parsing.
    #[serde(rename = "parse")]
    Parse,
    /// Validation.
    #[serde(rename = "validation")]
    Validation,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// The class of the exception behind a model failure (`ModelFailureExceptionKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelFailureExceptionKind {
    /// An API call error.
    #[serde(rename = "api_call")]
    ApiCall,
    /// A generic error.
    #[serde(rename = "generic")]
    Generic,
    /// A protocol error.
    #[serde(rename = "protocol")]
    Protocol,
    /// A provider business error.
    #[serde(rename = "provider_business")]
    ProviderBusiness,
    /// A transport error.
    #[serde(rename = "transport")]
    Transport,
    /// A type error.
    #[serde(rename = "type_error")]
    TypeError,
    /// A validation error.
    #[serde(rename = "validation")]
    Validation,
}

/// Whether a model supports reasoning (`ModelReasoningCapabilityStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelReasoningCapabilityStatus {
    /// Supported.
    #[serde(rename = "supported")]
    Supported,
    /// Unsupported.
    #[serde(rename = "unsupported")]
    Unsupported,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// The reasoning state (`ModelReasoningState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelReasoningState {
    /// Enabled.
    #[serde(rename = "enabled")]
    Enabled,
    /// Disabled.
    #[serde(rename = "disabled")]
    Disabled,
    /// The provider default.
    #[serde(rename = "provider_default")]
    ProviderDefault,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// How reasoning is controlled (`ModelReasoningControlType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelReasoningControlType {
    /// A fixed level.
    #[serde(rename = "fixed_level")]
    FixedLevel,
    /// A fixed budget.
    #[serde(rename = "fixed_budget")]
    FixedBudget,
    /// Adaptive.
    #[serde(rename = "adaptive")]
    Adaptive,
    /// A toggle.
    #[serde(rename = "toggle")]
    Toggle,
    /// The provider default.
    #[serde(rename = "provider_default")]
    ProviderDefault,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// An explicit reasoning request of a call (`ModelReasoningCallHint.explicit`); `state` and
/// `control_type` are never `unknown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelReasoningExplicitHint {
    /// The state.
    pub state: ModelReasoningState,
    /// The control type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_type: Option<ModelReasoningControlType>,
    /// The effective level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_level: Option<String>,
    /// The effective budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_budget_tokens: Option<i64>,
}

/// A call site declares only the reasoning intent of the user or business request; the provider
/// adapter decides the final facts (`ModelReasoningCallHint`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelReasoningCallHint {
    /// The requested level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_level: Option<String>,
    /// An explicit request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit: Option<ModelReasoningExplicitHint>,
}

/// The canonical reasoning facts of one final provider request (`ModelReasoningObservation`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelReasoningObservation {
    /// The capability.
    pub capability: ModelReasoningCapabilityStatus,
    // The order of the fields is the one `initialReasoningObservation` (adapters
    // runner-status.ts) writes, recorded in lanes/t23/stream_compare.out, not the interface's.
    /// The requested control.
    pub requested_control: ModelReasoningControlType,
    /// The requested state.
    pub requested_state: ModelReasoningState,
    /// The requested level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_level: Option<String>,
    /// The requested budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_budget_tokens: Option<i64>,
    /// The effective control.
    pub effective_control: ModelReasoningControlType,
    /// The effective state.
    pub effective_state: ModelReasoningState,
    /// The effective level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_level: Option<String>,
    /// The effective budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_budget_tokens: Option<i64>,
}

/// Facts specific to controlled calls (`ModelApiCustomAttributes`). Never prompts, messages,
/// headers, bodies, raw URLs, commands or tool I/O.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelApiCustomAttributes {
    /// The outer compaction attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction_outer_attempt: Option<i64>,
    /// The compaction trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction_trigger: Option<String>,
    /// The stream recovery number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_recovery_number: Option<i64>,
}

/// The classification of a model API call (`ModelApiCallObservation`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelApiCallObservation {
    /// The operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<ModelApiOperation>,
    /// The actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_kind: Option<ModelApiActorKind>,
    /// The operation instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// The logical call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_call_id: Option<String>,
    /// Why the call happens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_cause: Option<ModelApiCallCause>,
    /// The logical call this one follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_logical_call_id: Option<String>,
    /// Where the runtime runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_surface: Option<ModelApiRuntimeSurface>,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// The step index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_index: Option<i64>,
    /// The reasoning intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ModelReasoningCallHint>,
    /// Controlled extra facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<ModelApiCustomAttributes>,
}

/// The classification after the adapter resolved it (`ResolvedModelApiCallObservation`):
/// operation, actor and logical call are required, and `reasoning` holds the observed facts.
///
/// The original spreads the caller's object into it, so its key order is the caller's, and the
/// operation names the caller: see [`ResolvedModelApiCallObservation::wire_keys`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModelApiCallObservation {
    /// The operation.
    pub operation: ModelApiOperation,
    /// The actor.
    pub actor_kind: ModelApiActorKind,
    /// The operation instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// Why the call happens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_cause: Option<ModelApiCallCause>,
    /// Controlled extra facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<ModelApiCustomAttributes>,
    /// The observed reasoning facts.
    pub reasoning: ModelReasoningObservation,
    /// The logical call.
    pub logical_call_id: String,
    /// The logical call this one follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_logical_call_id: Option<String>,
    /// Where the runtime runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_surface: Option<ModelApiRuntimeSurface>,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// The step index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_index: Option<i64>,
}

impl ResolvedModelApiCallObservation {
    /// The keys in the original's order, recorded for every caller that writes more than the
    /// operation (lanes/t23/status_events_probe.out, cases `call: ...`): an agent step gives
    /// `operationId` before the reasoning is attached, a compaction gives `attributes` first and
    /// its logical call id itself, every other caller gives the operation only (`operationId` is
    /// then filled in last). An agent step without a caller's `operationId` has the third order
    /// in the original; no caller of the runtime sends one.
    fn wire_keys(&self) -> [&'static str; 11] {
        match self.operation {
            ModelApiOperation::AgentStep => [
                "operation",
                "actorKind",
                "operationId",
                "callCause",
                "attributes",
                "reasoning",
                "logicalCallId",
                "previousLogicalCallId",
                "runtimeSurface",
                "agentName",
                "stepIndex",
            ],
            ModelApiOperation::ContextCompaction => [
                "operation",
                "actorKind",
                "attributes",
                "operationId",
                "callCause",
                "logicalCallId",
                "previousLogicalCallId",
                "runtimeSurface",
                "reasoning",
                "agentName",
                "stepIndex",
            ],
            _ => [
                "operation",
                "actorKind",
                "callCause",
                "attributes",
                "reasoning",
                "logicalCallId",
                "previousLogicalCallId",
                "runtimeSurface",
                "agentName",
                "operationId",
                "stepIndex",
            ],
        }
    }
}

impl Serialize for ResolvedModelApiCallObservation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        fn entry<M: SerializeMap, T: Serialize>(
            map: &mut M,
            key: &str,
            value: Option<&T>,
        ) -> Result<(), M::Error> {
            value.map_or(Ok(()), |value| map.serialize_entry(key, value))
        }
        let mut map = serializer.serialize_map(None)?;
        for key in self.wire_keys() {
            match key {
                "operation" => entry(&mut map, key, Some(&self.operation))?,
                "actorKind" => entry(&mut map, key, Some(&self.actor_kind))?,
                "operationId" => entry(&mut map, key, self.operation_id.as_ref())?,
                "callCause" => entry(&mut map, key, self.call_cause.as_ref())?,
                "attributes" => entry(&mut map, key, self.attributes.as_ref())?,
                "reasoning" => entry(&mut map, key, Some(&self.reasoning))?,
                "logicalCallId" => entry(&mut map, key, Some(&self.logical_call_id))?,
                "previousLogicalCallId" => {
                    entry(&mut map, key, self.previous_logical_call_id.as_ref())?;
                }
                "runtimeSurface" => entry(&mut map, key, self.runtime_surface.as_ref())?,
                "agentName" => entry(&mut map, key, self.agent_name.as_ref())?,
                _ => entry(&mut map, key, self.step_index.as_ref())?,
            }
        }
        map.end()
    }
}

/// Classifies a call from its query source and the caller's observation
/// (`resolveModelApiCallObservation`). The result always has `operation`, `actor_kind` and a
/// non-blank `logical_call_id` (a fresh UUID when the caller gave none).
pub fn resolve_model_api_call_observation(
    query_source: Option<&str>,
    observation: Option<&ModelApiCallObservation>,
) -> ModelApiCallObservation {
    let (operation, actor_kind) = map_query_source_to_model_api_operation(query_source);
    let mut resolved = observation.cloned().unwrap_or_default();
    resolved.operation = Some(resolved.operation.unwrap_or(operation));
    resolved.actor_kind = Some(resolved.actor_kind.unwrap_or(actor_kind));
    let logical_call_id = resolved
        .logical_call_id
        .as_deref()
        .map(|id| id.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(crate::events::session_events::random_uuid);
    resolved.logical_call_id = Some(logical_call_id);
    resolved
}

fn map_query_source_to_model_api_operation(
    query_source: Option<&str>,
) -> (ModelApiOperation, ModelApiActorKind) {
    let trimmed = query_source.map(|source| source.trim_matches(zc_json::number::is_js_whitespace));
    match trimmed {
        Some("main_turn") => (ModelApiOperation::AgentStep, ModelApiActorKind::MainAgent),
        Some("subagent") => (ModelApiOperation::AgentStep, ModelApiActorKind::Subagent),
        Some("workflow_child") => (
            ModelApiOperation::AgentStep,
            ModelApiActorKind::WorkflowChild,
        ),
        Some("compact") => (
            ModelApiOperation::ContextCompaction,
            ModelApiActorKind::System,
        ),
        Some("session_title") => (ModelApiOperation::SessionTitle, ModelApiActorKind::System),
        Some("goal_summary_title") => (ModelApiOperation::GoalTitle, ModelApiActorKind::System),
        Some("target_completion_verification") => (
            ModelApiOperation::GoalVerification,
            ModelApiActorKind::System,
        ),
        Some("git_commit_message") => (
            ModelApiOperation::GitCommitMessage,
            ModelApiActorKind::System,
        ),
        Some("web_search_tool") => (ModelApiOperation::WebSearch, ModelApiActorKind::Tool),
        Some("web_fetch_processing") => (ModelApiOperation::WebFetch, ModelApiActorKind::Tool),
        Some("read_session_context") => (
            ModelApiOperation::ReadSessionContextExtract,
            ModelApiActorKind::Tool,
        ),
        Some("project_memory_extract") => (
            ModelApiOperation::ProjectMemoryExtract,
            ModelApiActorKind::System,
        ),
        Some("project_memory_dream") => (
            ModelApiOperation::ProjectMemoryDream,
            ModelApiActorKind::System,
        ),
        Some("project_memory_recall") => (
            ModelApiOperation::ProjectMemoryRecall,
            ModelApiActorKind::System,
        ),
        _ => (
            ModelApiOperation::ToolInternalModelCall,
            ModelApiActorKind::System,
        ),
    }
}

/// The sanitized identity of a provider endpoint (`ProviderEndpointIdentity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEndpointIdentity {
    /// The origin.
    pub origin: String,
    /// The route.
    pub route: String,
    /// The sanitizer version.
    pub sanitizer_version: String,
}

/// The identity telemetry may report (`TelemetryIdentitySnapshot`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryIdentitySnapshot {
    /// Whether the user is known.
    pub identity_state: AgentTelemetryIdentityState,
    /// The user subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_subject_id: Option<String>,
}

/// How the runtime was distributed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TelemetryRuntimeDistribution {
    /// From source.
    #[serde(rename = "source")]
    Source,
    /// A development bundle.
    #[serde(rename = "development_bundle")]
    DevelopmentBundle,
    /// A packaged build.
    #[serde(rename = "packaged")]
    Packaged,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// The resource attributes of telemetry (`TelemetryResourceContext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryResourceContext {
    /// The build commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_commit_id: Option<String>,
    /// The CLI version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<String>,
    /// The deployment environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployment_environment: Option<String>,
    /// The installation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installation_id: Option<String>,
    /// The product version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_version: Option<String>,
    /// How the runtime was distributed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_distribution: Option<TelemetryRuntimeDistribution>,
    /// Where the runtime runs.
    pub runtime_surface: ModelApiRuntimeSurface,
    /// The service instance.
    pub service_instance_id: String,
    /// The service name.
    pub service_name: String,
}

/// The provider API family of a request (`ModelApiOperationKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelApiOperationKind {
    /// Anthropic messages.
    #[serde(rename = "messages")]
    Messages,
    /// OpenAI chat completions.
    #[serde(rename = "chat_completions")]
    ChatCompletions,
    /// OpenAI responses.
    #[serde(rename = "responses")]
    Responses,
    /// Gemini generate content.
    #[serde(rename = "generate_content")]
    GenerateContent,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// Where a logical call failed (`ModelCallFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelCallFailureStage {
    /// Resolving the target.
    #[serde(rename = "resolve_target")]
    ResolveTarget,
    /// The attempts.
    #[serde(rename = "attempts")]
    Attempts,
    /// The fallback.
    #[serde(rename = "fallback")]
    Fallback,
    /// Aggregation.
    #[serde(rename = "aggregate")]
    Aggregate,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// Where an attempt failed (`ModelAttemptFailureStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelAttemptFailureStage {
    /// Configuration.
    #[serde(rename = "configuration")]
    Configuration,
    /// Connecting.
    #[serde(rename = "connect")]
    Connect,
    /// The response.
    #[serde(rename = "response")]
    Response,
    /// The stream.
    #[serde(rename = "stream")]
    Stream,
    /// Parsing.
    #[serde(rename = "parse")]
    Parse,
    /// Validation.
    #[serde(rename = "validation")]
    Validation,
    /// Unhandled.
    #[serde(rename = "unhandled")]
    Unhandled,
}

/// The bounded finish reason the provider or SDK actually returned; the domain layer does not
/// fold it into "other" (`ModelFinishReason`).
pub type ModelFinishReason = String;

/// The resolved target of a model call (`ResolvedModelTelemetryDescriptor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModelTelemetryDescriptor {
    /// The provider.
    pub provider_id: String,
    /// The provider kind.
    pub provider_kind: String,
    /// The provider origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_origin: Option<String>,
    /// The provider route.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_route: Option<String>,
    /// The reasoning facts.
    pub reasoning: ModelReasoningObservation,
    /// The requested model.
    pub requested_model: String,
}

/// The model the response named (`ResponseModelTelemetryDescriptor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseModelTelemetryDescriptor {
    /// The model.
    pub model: String,
}

/// The cause of a logical call: `initial`, or another cause with the previous call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "callCause")]
pub enum ModelCallTraceCause {
    /// The first call.
    #[serde(rename = "initial")]
    Initial,
    /// A continuation.
    #[serde(rename = "continuation", rename_all = "camelCase")]
    Continuation {
        /// The previous logical call.
        previous_logical_call_id: String,
    },
    /// A fallback replacement.
    #[serde(rename = "fallback_replacement", rename_all = "camelCase")]
    FallbackReplacement {
        /// The previous logical call.
        previous_logical_call_id: String,
    },
    /// A recovery.
    #[serde(rename = "recovery", rename_all = "camelCase")]
    Recovery {
        /// The previous logical call.
        previous_logical_call_id: String,
    },
}

/// The start of a model call span (`ModelCallTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCallTraceStart {
    /// The logical call.
    pub logical_call_id: String,
    /// The model role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_role: Option<String>,
    /// The operation.
    pub operation: ModelApiOperation,
    /// The requested target.
    pub requested: ResolvedModelTelemetryDescriptor,
    /// Whether the call streams.
    pub streaming: bool,
    /// The cause.
    #[serde(flatten)]
    pub cause: ModelCallTraceCause,
}

/// The cause of an attempt: `initial`, or a retry or fallback after a previous request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "attemptCause")]
pub enum ModelAttemptTraceCause {
    /// The first attempt.
    #[serde(rename = "initial")]
    Initial,
    /// A retry.
    #[serde(rename = "retry", rename_all = "camelCase")]
    Retry {
        /// The previous request.
        previous_request_id: String,
        /// The delay before this attempt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry_delay_ms: Option<i64>,
    },
    /// A fallback.
    #[serde(rename = "fallback", rename_all = "camelCase")]
    Fallback {
        /// The previous request.
        previous_request_id: String,
        /// The delay before this attempt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry_delay_ms: Option<i64>,
    },
}

/// The start of an attempt span (`ModelAttemptTraceStart`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAttemptTraceStart {
    /// The provider API family.
    pub api_operation: ModelApiOperationKind,
    /// The attempt number.
    pub attempt_number: i64,
    /// The attempt limit.
    pub max_attempts: i64,
    /// The request.
    pub request_id: String,
    /// The target.
    pub target: ResolvedModelTelemetryDescriptor,
    /// The transport.
    pub transport: ModelTransportKind,
    /// The cause.
    #[serde(flatten)]
    pub cause: ModelAttemptTraceCause,
}

/// The writer of a model call span (`ModelCallSpanWriter`).
pub trait ModelCallSpanWriter: AgentTelemetryScope {
    /// Starts an attempt span.
    fn start_attempt(&self, input: &ModelAttemptTraceStart) -> Box<dyn ModelAttemptSpanWriter>;
    /// A fallback was selected.
    fn mark_fallback_selected(&self, reason: &str);
    /// The call completed.
    fn finish_completed(&self);
    /// The call failed.
    fn finish_failed(
        &self,
        stage: ModelCallFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The call was abandoned.
    fn finish_abandoned(&self, reason: AgentTelemetryAbandonReason);
    /// The call was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// The writer of an attempt span (`ModelAttemptSpanWriter`).
pub trait ModelAttemptSpanWriter: AgentTelemetryScope {
    /// The provider's request id.
    fn set_provider_request_id(&self, request_id: &str);
    /// The response model.
    fn set_response_model(&self, model: &ResponseModelTelemetryDescriptor);
    /// The effective reasoning state.
    fn set_effective_reasoning_state(&self, state: ModelReasoningState);
    /// The effective reasoning control.
    fn set_effective_reasoning_control(&self, control: ModelReasoningControlType);
    /// The effective reasoning level.
    fn set_effective_reasoning_level(&self, level: &str);
    /// The effective reasoning budget.
    fn set_effective_reasoning_budget_tokens(&self, tokens: i64);
    /// The finish reason.
    fn set_finish_reason(&self, reason: &str);
    /// Input tokens.
    fn set_input_tokens(&self, tokens: i64);
    /// Output tokens.
    fn set_output_tokens(&self, tokens: i64);
    /// Reasoning tokens.
    fn set_reasoning_tokens(&self, tokens: i64);
    /// Cache read tokens.
    fn set_cache_read_tokens(&self, tokens: i64);
    /// Cache write tokens.
    fn set_cache_write_tokens(&self, tokens: i64);
    /// Whether output was committed.
    fn set_stream_output_committed(&self, committed: bool);
    /// The HTTP status.
    fn set_http_status_code(&self, status_code: i64);
    /// The provider's error code.
    fn set_provider_error_code(&self, code: &str);
    /// The provider's error message.
    fn set_provider_error_message(&self, message: &str);
    /// The Retry-After delay.
    fn set_retry_after_ms(&self, delay_ms: i64);
    /// The first provider event arrived.
    fn mark_first_provider_event(&self);
    /// The first content arrived.
    fn mark_first_content(&self);
    /// The first text arrived.
    fn mark_first_text(&self);
    /// The stream stalled.
    fn mark_stream_stalled(&self, idle_ms: i64);
    /// Request observations are mapped to attributes and events by the distribution's
    /// implementation.
    fn record_request_observation(&self, observation: &ModelRequestObservation);
    /// The attempt completed.
    fn finish_completed(&self);
    /// The attempt failed.
    fn finish_failed(
        &self,
        stage: ModelAttemptFailureStage,
        category: AgentTelemetryErrorCategory,
        error: TelemetryError<'_>,
    );
    /// The attempt was abandoned.
    fn finish_abandoned(&self, reason: AgentTelemetryAbandonReason);
    /// The attempt was cancelled.
    fn finish_cancelled(&self, reason: AgentTelemetryCancellationReason);
}

/// Starts model call spans (`ModelExecutionTelemetryPort`).
pub trait ModelExecutionTelemetryPort: Send + Sync {
    /// Starts a call span.
    fn start_call(&self, input: &ModelCallTraceStart) -> Box<dyn ModelCallSpanWriter>;
}

/// The process-level owner shared by app injection and standalone initialization; one CLI
/// process creates exactly one (`AgentTelemetryRuntimeOwner`).
pub trait AgentTelemetryRuntimeOwner: Send + Sync {
    /// Agent execution spans.
    fn agent_execution(&self) -> &dyn AgentExecutionTelemetryPort;
    /// Whether telemetry is on.
    fn enabled(&self) -> bool;
    /// Model execution spans.
    fn model_execution(&self) -> &dyn ModelExecutionTelemetryPort;
    /// The status sink fed to model requests.
    fn status_sink(&self) -> Option<&dyn ModelStatusSink> {
        None
    }
    /// Abandons a session's spans.
    fn abandon_session(&self, session_id: &str);
    /// Flushes pending data.
    fn flush(&self, timeout_ms: Option<i64>);
    /// Shuts telemetry down.
    fn shutdown(&self, timeout_ms: Option<i64>);
    /// Updates the reported identity.
    fn update_identity(&self, snapshot: &TelemetryIdentitySnapshot);
}

/// A classified model API call (`ModelApiCallDescriptor`); the observation always has
/// operation, actor and logical call set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelApiCallDescriptor {
    /// The classification.
    pub observation: ModelApiCallObservation,
    /// The provider.
    pub provider_id: ModelProviderId,
    /// The model.
    pub model_id: ModelId,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn query_sources_map_to_operations() {
        let cases = [
            (
                Some(" main_turn "),
                ModelApiOperation::AgentStep,
                ModelApiActorKind::MainAgent,
            ),
            (
                Some("compact"),
                ModelApiOperation::ContextCompaction,
                ModelApiActorKind::System,
            ),
            (
                Some("web_search_tool"),
                ModelApiOperation::WebSearch,
                ModelApiActorKind::Tool,
            ),
            (
                Some("read_session_context"),
                ModelApiOperation::ReadSessionContextExtract,
                ModelApiActorKind::Tool,
            ),
            (
                Some("other"),
                ModelApiOperation::ToolInternalModelCall,
                ModelApiActorKind::System,
            ),
            (
                None,
                ModelApiOperation::ToolInternalModelCall,
                ModelApiActorKind::System,
            ),
        ];
        for (source, operation, actor) in cases {
            let resolved = resolve_model_api_call_observation(source, None);
            assert_eq!(resolved.operation, Some(operation), "{source:?}");
            assert_eq!(resolved.actor_kind, Some(actor), "{source:?}");
            assert_eq!(resolved.logical_call_id.as_deref().map(str::len), Some(36));
        }
    }

    #[test]
    fn caller_observation_wins_and_keeps_its_logical_call() {
        let observation = ModelApiCallObservation {
            actor_kind: Some(ModelApiActorKind::Tool),
            logical_call_id: Some(" call-1 ".to_string()),
            step_index: Some(3),
            ..ModelApiCallObservation::default()
        };
        let resolved = resolve_model_api_call_observation(Some("subagent"), Some(&observation));
        assert_eq!(resolved.operation, Some(ModelApiOperation::AgentStep));
        assert_eq!(resolved.actor_kind, Some(ModelApiActorKind::Tool));
        assert_eq!(resolved.logical_call_id.as_deref(), Some("call-1"));
        assert_eq!(resolved.step_index, Some(3));
        let blank = ModelApiCallObservation {
            logical_call_id: Some("  ".to_string()),
            ..ModelApiCallObservation::default()
        };
        let resolved = resolve_model_api_call_observation(None, Some(&blank));
        assert_ne!(resolved.logical_call_id.as_deref(), Some("  "));
    }

    #[test]
    fn call_trace_start_flattens_its_cause() {
        let value = json!({
            "logicalCallId": "l2",
            "operation": "agent_step",
            "requested": {
                "providerId": "p", "providerKind": "anthropic",
                "reasoning": {
                    "capability": "supported", "requestedState": "enabled",
                    "requestedControl": "adaptive", "effectiveState": "enabled",
                    "effectiveControl": "adaptive"
                },
                "requestedModel": "m"
            },
            "streaming": true,
            "callCause": "recovery",
            "previousLogicalCallId": "l1"
        });
        let start: ModelCallTraceStart = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            start.cause,
            ModelCallTraceCause::Recovery {
                previous_logical_call_id: "l1".to_string()
            }
        );
        assert_eq!(serde_json::to_value(&start).unwrap(), value);
    }
}
