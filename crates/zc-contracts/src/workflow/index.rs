//! Port of `apps/zcode-cli/packages/contracts/src/workflow/index.ts`: the contracts of the
//! phase-and-graph workflow runs (definitions, run snapshots, graph records, the scheduler
//! state derived from a graph) and their store ports.
//!
//! Differences from the TypeScript:
//! - `export * from "./script.js"` re-exports `super::script`, which no lane of wave 1 ports
//!   yet.
//! - Inline enums of the schemas (`kind: z.enum(["phase", "task"])`, the recovery `action`, the
//!   critic `verdict`) are named enums here ([`WorkflowGraphNodeKind`],
//!   [`WorkflowRecoveryActionKind`], [`WorkflowCriticVerdict`]); inline objects are named
//!   structs ([`WorkflowSchedulerBlockedNode`], [`WorkflowSchedulerCounts`], ...).
//! - `WorkflowGraphRecord` is an untagged enum whose variants carry `recordType` as a one-value
//!   enum field at its declared position (lane o4's rule for unions whose discriminator is not
//!   the first key: the `op` record declares `collectionId` and `edgeIds` before it).
//! - `deriveWorkflowSessionLinks(snapshot: Pick<..., "activities" | "runId">)` takes the two
//!   picked fields as parameters.
//! - Fractional numbers (`confidenceThreshold`, `drainingChangeHours`) are `f64` written the way
//!   JavaScript writes numbers; counts are `i64`.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelToken;
use zc_schema::{
    IssueSpec, PathSegment, Schema, array, boolean, discriminated_union, enum_, literal, number,
    object, record, string, unknown,
};

use crate::interfaces::session_port::PortError;

// script.rs (the port of workflow/script.ts) belongs to no lane of wave 1 and is still empty;
// the re-export matches nothing until it is ported.
#[allow(unused_imports)]
pub use super::script::*;

/// Declares a string enum: one serde rename per variant and `as_str()`.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }
        }
    };
}

/// Declares a one-value string enum used as the discriminator field of a union variant.
macro_rules! literal_enum {
    ($(#[$meta:meta])* $name:ident = $text:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        pub enum $name {
            #[doc = concat!("`\"", $text, "\"`")]
            #[default]
            #[serde(rename = $text)]
            Value,
        }
    };
}

pub fn workflow_kind_schema() -> Schema {
    string().min(1)
}

/// The type inferred from [`workflow_kind_schema`].
pub type WorkflowKind = String;

pub fn workflow_phase_id_schema() -> Schema {
    string().min(1)
}

/// The type inferred from [`workflow_phase_id_schema`].
pub type WorkflowPhaseId = String;

pub fn workflow_run_status_schema() -> Schema {
    enum_(&[
        "pending",
        "running",
        "paused",
        "completed",
        "failed",
        "cancelled",
    ])
}

string_enum!(
    /// The type inferred from [`workflow_run_status_schema`].
    WorkflowRunStatus {
        Pending = "pending",
        Running = "running",
        Paused = "paused",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
    }
);

pub fn workflow_node_status_schema() -> Schema {
    enum_(&[
        "pending",
        "active",
        "completed",
        "failed",
        "skipped",
        "cancelled",
    ])
}

string_enum!(
    /// The type inferred from [`workflow_node_status_schema`].
    WorkflowNodeStatus {
        Pending = "pending",
        Active = "active",
        Completed = "completed",
        Failed = "failed",
        Skipped = "skipped",
        Cancelled = "cancelled",
    }
);

pub fn workflow_graph_collection_status_schema() -> Schema {
    enum_(&["active", "draining", "exhausted"])
}

string_enum!(
    /// The type inferred from [`workflow_graph_collection_status_schema`].
    WorkflowGraphCollectionStatus {
        Active = "active",
        Draining = "draining",
        Exhausted = "exhausted",
    }
);

pub fn expert_workflow_phase_schema() -> Schema {
    enum_(&[
        "clarify",
        "task_analysis",
        "arch_decompose",
        "env_setup",
        "meta_prompt",
        "exec",
        "final_critic",
        "complete",
    ])
}

string_enum!(
    /// The type inferred from [`expert_workflow_phase_schema`].
    ExpertWorkflowPhase {
        Clarify = "clarify",
        TaskAnalysis = "task_analysis",
        ArchDecompose = "arch_decompose",
        EnvSetup = "env_setup",
        MetaPrompt = "meta_prompt",
        Exec = "exec",
        FinalCritic = "final_critic",
        Complete = "complete",
    }
);

fn positive_int() -> Schema {
    number().int().positive()
}

fn nonnegative_int() -> Schema {
    number().int().nonnegative()
}

pub fn workflow_strategy_schema() -> Schema {
    object([
        (
            "clarify",
            object([
                ("confidenceThreshold", number()),
                ("maxRounds", positive_int()),
                ("minRounds", nonnegative_int()),
            ]),
        ),
        (
            "executor",
            object([
                ("drainingChangeHours", number().positive()),
                ("frontierTarget", positive_int()),
                ("maxConcurrentLoops", positive_int()),
                ("maxConsecutiveErrors", positive_int()),
                ("maxPlannerRuns", positive_int()),
            ]),
        ),
        ("finalCritic", object([("maxIterations", positive_int())])),
        ("reactLoop", object([("maxRounds", positive_int())])),
    ])
}

/// The `clarify` part of [`WorkflowStrategy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowClarifyStrategy {
    #[serde(with = "crate::events::session_events::js_number")]
    pub confidence_threshold: f64,
    pub max_rounds: i64,
    pub min_rounds: i64,
}

/// The `executor` part of [`WorkflowStrategy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowExecutorStrategy {
    #[serde(with = "crate::events::session_events::js_number")]
    pub draining_change_hours: f64,
    pub frontier_target: i64,
    pub max_concurrent_loops: i64,
    pub max_consecutive_errors: i64,
    pub max_planner_runs: i64,
}

/// The `finalCritic` part of [`WorkflowStrategy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowFinalCriticStrategy {
    pub max_iterations: i64,
}

/// The `reactLoop` part of [`WorkflowStrategy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowReactLoopStrategy {
    pub max_rounds: i64,
}

/// The type inferred from [`workflow_strategy_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStrategy {
    pub clarify: WorkflowClarifyStrategy,
    pub executor: WorkflowExecutorStrategy,
    pub final_critic: WorkflowFinalCriticStrategy,
    pub react_loop: WorkflowReactLoopStrategy,
}

pub fn expert_workflow_strategy_schema() -> Schema {
    workflow_strategy_schema()
}

pub type ExpertWorkflowStrategy = WorkflowStrategy;

pub fn workflow_phase_behavior_schema() -> Schema {
    enum_(&["agent", "scheduled_graph", "critic", "complete"])
}

string_enum!(
    /// The type inferred from [`workflow_phase_behavior_schema`].
    WorkflowPhaseBehavior {
        Agent = "agent",
        ScheduledGraph = "scheduled_graph",
        Critic = "critic",
        Complete = "complete",
    }
);

fn agent_behavior() -> WorkflowPhaseBehavior {
    WorkflowPhaseBehavior::Agent
}

pub fn workflow_graph_seed_source_schema() -> Schema {
    object([
        ("gateAfterPhase", workflow_phase_id_schema().optional()),
        ("targetPhase", workflow_phase_id_schema()),
    ])
}

/// The type inferred from [`workflow_graph_seed_source_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphSeedSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate_after_phase: Option<WorkflowPhaseId>,
    pub target_phase: WorkflowPhaseId,
}

pub fn workflow_phase_definition_schema() -> Schema {
    object([
        ("artifactPath", string().optional()),
        (
            "behavior",
            workflow_phase_behavior_schema().default_("agent"),
        ),
        ("description", string().min(1)),
        (
            "nodePromptsFromArtifact",
            object([("targetPhase", workflow_phase_id_schema())]).optional(),
        ),
        ("phase", workflow_phase_id_schema()),
        (
            "seedGraphFromArtifact",
            workflow_graph_seed_source_schema().optional(),
        ),
        ("title", string().min(1)),
    ])
}

/// The `nodePromptsFromArtifact` of [`WorkflowPhaseDefinition`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNodePromptsSource {
    pub target_phase: WorkflowPhaseId,
}

/// The type inferred from [`workflow_phase_definition_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPhaseDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
    #[serde(default = "agent_behavior")]
    pub behavior: WorkflowPhaseBehavior,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_prompts_from_artifact: Option<WorkflowNodePromptsSource>,
    pub phase: WorkflowPhaseId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_graph_from_artifact: Option<WorkflowGraphSeedSource>,
    pub title: String,
}

pub fn workflow_definition_schema() -> Schema {
    object([
        ("definitionId", string().min(1)),
        ("definitionVersion", string().min(1)),
        ("description", string().optional()),
        ("kind", workflow_kind_schema()),
        ("phaseOrder", array(workflow_phase_id_schema()).min(1)),
        ("phases", array(workflow_phase_definition_schema()).min(1)),
        ("strategy", workflow_strategy_schema()),
        ("title", string().min(1)),
    ])
    .super_refine(|definition, context| {
        let issue = |message: String, key: &str| {
            IssueSpec::custom(message).path(vec![PathSegment::Key(key.to_string())])
        };
        let strings_at = |key: &str, field: Option<&str>| -> Vec<String> {
            definition
                .get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| match field {
                            Some(field) => item.get(field).and_then(Value::as_str),
                            None => item.as_str(),
                        })
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };

        let mut seen_phases: Vec<String> = Vec::new();
        for phase in strings_at("phases", Some("phase")) {
            if seen_phases.contains(&phase) {
                context.add_issue(issue(
                    format!("Duplicate workflow phase definition: {phase}"),
                    "phases",
                ));
            } else {
                seen_phases.push(phase);
            }
        }

        let mut seen_order: Vec<String> = Vec::new();
        for phase in strings_at("phaseOrder", None) {
            if seen_order.contains(&phase) {
                context.add_issue(issue(
                    format!("Duplicate workflow phase order entry: {phase}"),
                    "phaseOrder",
                ));
            } else {
                seen_order.push(phase.clone());
            }
            if !seen_phases.contains(&phase) {
                context.add_issue(issue(
                    format!("Workflow phaseOrder references unknown phase: {phase}"),
                    "phaseOrder",
                ));
            }
        }

        for phase in &seen_phases {
            if !seen_order.contains(phase) {
                context.add_issue(issue(
                    format!("Workflow phase definition is missing from phaseOrder: {phase}"),
                    "phases",
                ));
            }
        }
    })
}

/// The type inferred from [`workflow_definition_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDefinition {
    pub definition_id: String,
    pub definition_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: WorkflowKind,
    pub phase_order: Vec<WorkflowPhaseId>,
    pub phases: Vec<WorkflowPhaseDefinition>,
    pub strategy: WorkflowStrategy,
    pub title: String,
}

pub fn workflow_artifact_schema() -> Schema {
    object([
        ("contentType", string()),
        ("createdAt", string()),
        ("label", string()),
        ("path", string()),
        ("phase", workflow_phase_id_schema().optional()),
    ])
}

/// The type inferred from [`workflow_artifact_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowArtifact {
    pub content_type: String,
    pub created_at: String,
    pub label: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
}

pub fn workflow_phase_snapshot_schema() -> Schema {
    object([
        ("artifactPath", string().optional()),
        ("activityId", string().optional()),
        ("completedAt", string().optional()),
        ("error", string().optional()),
        ("phase", workflow_phase_id_schema()),
        ("sessionId", string().optional()),
        ("startedAt", string().optional()),
        ("status", workflow_node_status_schema()),
        ("traceId", string().optional()),
        ("turnId", string().optional()),
    ])
}

/// The type inferred from [`workflow_phase_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPhaseSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub phase: WorkflowPhaseId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    pub status: WorkflowNodeStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

pub fn workflow_activity_kind_schema() -> Schema {
    enum_(&[
        "agent_session",
        "planner_agent",
        "subplanner_agent",
        "actor_agent",
        "critic_agent",
    ])
}

string_enum!(
    /// The type inferred from [`workflow_activity_kind_schema`].
    WorkflowActivityKind {
        AgentSession = "agent_session",
        PlannerAgent = "planner_agent",
        SubplannerAgent = "subplanner_agent",
        ActorAgent = "actor_agent",
        CriticAgent = "critic_agent",
    }
);

pub fn workflow_session_link_status_schema() -> Schema {
    enum_(&[
        "starting",
        "running",
        "retrying_model",
        "waiting_permission",
        "completed",
        "failed",
        "cancelled",
    ])
}

string_enum!(
    /// The type inferred from [`workflow_session_link_status_schema`].
    WorkflowSessionLinkStatus {
        Starting = "starting",
        Running = "running",
        RetryingModel = "retrying_model",
        WaitingPermission = "waiting_permission",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
    }
);

pub fn workflow_failure_kind_schema() -> Schema {
    enum_(&[
        "network",
        "rate_limit",
        "timeout",
        "auth",
        "provider",
        "model_context",
        "configuration",
        "permission",
        "tool",
        "cancelled",
        "unknown",
    ])
}

string_enum!(
    /// The type inferred from [`workflow_failure_kind_schema`].
    WorkflowFailureKind {
        Network = "network",
        RateLimit = "rate_limit",
        Timeout = "timeout",
        Auth = "auth",
        Provider = "provider",
        ModelContext = "model_context",
        Configuration = "configuration",
        Permission = "permission",
        Tool = "tool",
        Cancelled = "cancelled",
        Unknown = "unknown",
    }
);

pub fn workflow_failure_schema() -> Schema {
    object([
        ("activityId", string().optional()),
        ("code", string().optional()),
        ("kind", workflow_failure_kind_schema()),
        ("message", string()),
        ("nodeId", string().optional()),
        ("phase", workflow_phase_id_schema().optional()),
        ("recoverable", boolean()),
        ("retryable", boolean()),
        ("sessionId", string().optional()),
        ("traceId", string().optional()),
        ("turnId", string().optional()),
    ])
}

/// The type inferred from [`workflow_failure_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowFailure {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub kind: WorkflowFailureKind,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    pub recoverable: bool,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

pub fn workflow_recovery_action_schema() -> Schema {
    object([
        (
            "action",
            enum_(&["retry", "retry_with_current_model", "skip_node", "cancel"]),
        ),
        ("activityId", string().optional()),
        ("destructive", boolean().optional()),
        ("label", string()),
        ("nodeId", string().optional()),
        ("phase", workflow_phase_id_schema().optional()),
    ])
}

string_enum!(
    /// The `action` of [`WorkflowRecoveryAction`].
    WorkflowRecoveryActionKind {
        Retry = "retry",
        RetryWithCurrentModel = "retry_with_current_model",
        SkipNode = "skip_node",
        Cancel = "cancel",
    }
);

/// The type inferred from [`workflow_recovery_action_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRecoveryAction {
    pub action: WorkflowRecoveryActionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
}

pub fn workflow_session_link_schema() -> Schema {
    object([
        ("activityId", string()),
        ("attempt", positive_int()),
        ("completedAt", string().optional()),
        ("kind", workflow_activity_kind_schema()),
        ("model", string().optional()),
        ("nodeId", string().optional()),
        ("parentSessionId", string().optional()),
        ("phase", workflow_phase_id_schema()),
        ("runId", string()),
        ("sessionId", string().optional()),
        ("startedAt", string()),
        ("status", workflow_session_link_status_schema()),
        ("traceId", string().optional()),
        ("turnId", string().optional()),
    ])
}

/// The type inferred from [`workflow_session_link_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSessionLink {
    pub activity_id: String,
    pub attempt: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    pub kind: WorkflowActivityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    pub phase: WorkflowPhaseId,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub started_at: String,
    pub status: WorkflowSessionLinkStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

fn string_list_default() -> Schema {
    array(string()).default_(Value::Array(Vec::new()))
}

pub fn workflow_activity_snapshot_schema() -> Schema {
    object([
        ("activityId", string()),
        ("artifactPath", string().optional()),
        ("completedAt", string().optional()),
        ("error", string().optional()),
        ("inputArtifactPaths", string_list_default()),
        ("kind", workflow_activity_kind_schema()),
        ("model", string().optional()),
        ("nodeId", string().optional()),
        ("outputArtifactPaths", string_list_default()),
        ("parentSessionId", string().optional()),
        ("phase", workflow_phase_id_schema()),
        ("sessionId", string().optional()),
        ("startedAt", string()),
        ("status", workflow_node_status_schema()),
        ("traceId", string().optional()),
        ("turnId", string().optional()),
    ])
}

/// The type inferred from [`workflow_activity_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowActivitySnapshot {
    pub activity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub input_artifact_paths: Vec<String>,
    pub kind: WorkflowActivityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default)]
    pub output_artifact_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    pub phase: WorkflowPhaseId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub started_at: String,
    pub status: WorkflowNodeStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

string_enum!(
    /// `"phase" | "task"`: the `kind` of a graph node.
    WorkflowGraphNodeKind {
        Phase = "phase",
        Task = "task",
    }
);

fn phase_kind() -> WorkflowGraphNodeKind {
    WorkflowGraphNodeKind::Phase
}

fn task_kind() -> WorkflowGraphNodeKind {
    WorkflowGraphNodeKind::Task
}

pub fn workflow_graph_node_schema() -> Schema {
    object([
        ("collectionId", string().optional()),
        ("id", string()),
        ("attempts", nonnegative_int().optional()),
        ("dependsOn", string_list_default()),
        ("description", string().optional()),
        ("error", string().optional()),
        ("kind", enum_(&["phase", "task"]).default_("phase")),
        ("phase", workflow_phase_id_schema().optional()),
        ("prompt", string().optional()),
        ("reopenAttempts", nonnegative_int().optional()),
        ("status", workflow_node_status_schema()),
        ("title", string()),
    ])
}

/// The type inferred from [`workflow_graph_node_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<i64>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default = "phase_kind")]
    pub kind: WorkflowGraphNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopen_attempts: Option<i64>,
    pub status: WorkflowNodeStatus,
    pub title: String,
}

pub fn workflow_graph_edge_schema() -> Schema {
    object([("from", string()), ("to", string())])
}

/// The type inferred from [`workflow_graph_edge_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowGraphEdge {
    pub from: String,
    pub to: String,
}

pub fn workflow_graph_collection_schema() -> Schema {
    object([
        ("analyzedNodeIds", array(string()).optional()),
        ("collectionId", string()),
        ("errorCount", nonnegative_int().optional()),
        ("exhausted", boolean().optional()),
        ("explorable", boolean().optional()),
        ("frontierTarget", positive_int().optional()),
        ("goal", string().optional()),
        ("lastCompletionAt", string().optional()),
        ("lastGraphChangeAt", string().optional()),
        ("metric", string().optional()),
        ("nodeIds", array(string()).optional()),
        ("phase", workflow_phase_id_schema().optional()),
        ("plannerRuns", nonnegative_int().optional()),
        (
            "status",
            workflow_graph_collection_status_schema().optional(),
        ),
        ("title", string().optional()),
    ])
}

/// The type inferred from [`workflow_graph_collection_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphCollection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyzed_node_ids: Option<Vec<String>>,
    pub collection_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhausted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explorable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontier_target: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_completion_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_graph_change_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planner_runs: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<WorkflowGraphCollectionStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

pub fn workflow_graph_schema() -> Schema {
    object([
        (
            "collections",
            array(workflow_graph_collection_schema()).optional(),
        ),
        ("edges", array(workflow_graph_edge_schema())),
        ("nodes", array(workflow_graph_node_schema())),
    ])
}

/// The type inferred from [`workflow_graph_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraph {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collections: Option<Vec<WorkflowGraphCollection>>,
    pub edges: Vec<WorkflowGraphEdge>,
    pub nodes: Vec<WorkflowGraphNode>,
}

pub fn workflow_graph_planner_node_schema() -> Schema {
    object([
        ("collectionId", string().optional()),
        ("dependsOn", string_list_default()),
        ("description", string().optional()),
        ("id", string()),
        ("kind", enum_(&["phase", "task"]).default_("task")),
        ("phase", workflow_phase_id_schema().optional()),
        ("prompt", string().optional()),
        ("title", string()),
    ])
}

/// The type inferred from [`workflow_graph_planner_node_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphPlannerNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub id: String,
    #[serde(default = "task_kind")]
    pub kind: WorkflowGraphNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    pub title: String,
}

fn empty_array() -> Value {
    Value::Array(Vec::new())
}

pub fn workflow_graph_planner_result_schema() -> Schema {
    object([
        ("collectionNodeIds", array(string()).optional()),
        (
            "edges",
            array(workflow_graph_edge_schema()).default_(empty_array()),
        ),
        ("exhausted", boolean().optional()),
        (
            "nodes",
            array(workflow_graph_planner_node_schema()).default_(empty_array()),
        ),
        ("reasoning", string().optional()),
    ])
}

/// The type inferred from [`workflow_graph_planner_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphPlannerResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_node_ids: Option<Vec<String>>,
    #[serde(default)]
    pub edges: Vec<WorkflowGraphEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhausted: Option<bool>,
    #[serde(default)]
    pub nodes: Vec<WorkflowGraphPlannerNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
}

pub fn workflow_graph_seed_collection_schema() -> Schema {
    object([
        ("collectionId", string()),
        ("explorable", boolean().optional()),
        ("frontierTarget", positive_int().optional()),
        ("goal", string().optional()),
        ("metric", string().optional()),
        ("nodeIds", string_list_default()),
        ("phase", workflow_phase_id_schema().optional()),
        ("title", string().optional()),
    ])
}

/// The type inferred from [`workflow_graph_seed_collection_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphSeedCollection {
    pub collection_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explorable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontier_target: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    #[serde(default)]
    pub node_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

pub fn workflow_graph_seed_schema() -> Schema {
    object([
        (
            "collections",
            array(workflow_graph_seed_collection_schema()).default_(empty_array()),
        ),
        (
            "edges",
            array(workflow_graph_edge_schema()).default_(empty_array()),
        ),
        (
            "nodes",
            array(workflow_graph_planner_node_schema()).default_(empty_array()),
        ),
        ("reasoning", string().optional()),
    ])
}

/// The type inferred from [`workflow_graph_seed_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphSeed {
    #[serde(default)]
    pub collections: Vec<WorkflowGraphSeedCollection>,
    #[serde(default)]
    pub edges: Vec<WorkflowGraphEdge>,
    #[serde(default)]
    pub nodes: Vec<WorkflowGraphPlannerNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
}

pub fn workflow_node_prompt_update_schema() -> Schema {
    object([
        ("description", string().min(1).optional()),
        ("id", string().min(1)),
        ("prompt", string().min(1).optional()),
        ("title", string().min(1).optional()),
    ])
    .refine(
        |update| {
            ["description", "prompt", "title"]
                .iter()
                .any(|key| update.get(key).is_some())
        },
        "Workflow node prompt update must include prompt, description, or title",
    )
}

/// The type inferred from [`workflow_node_prompt_update_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNodePromptUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

pub fn workflow_node_prompt_update_set_schema() -> Schema {
    object([
        (
            "nodes",
            array(workflow_node_prompt_update_schema()).default_(empty_array()),
        ),
        ("reasoning", string().optional()),
    ])
}

/// The type inferred from [`workflow_node_prompt_update_set_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNodePromptUpdateSet {
    #[serde(default)]
    pub nodes: Vec<WorkflowNodePromptUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
}

pub fn workflow_critic_severity_schema() -> Schema {
    enum_(&["critical", "major", "minor"])
}

string_enum!(
    /// The type inferred from [`workflow_critic_severity_schema`].
    WorkflowCriticSeverity {
        Critical = "critical",
        Major = "major",
        Minor = "minor",
    }
);

pub fn workflow_critic_reopen_proposal_schema() -> Schema {
    object([
        ("nodeId", string().min(1)),
        ("reason", string().min(1)),
        ("severity", workflow_critic_severity_schema().optional()),
    ])
}

/// The type inferred from [`workflow_critic_reopen_proposal_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowCriticReopenProposal {
    pub node_id: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<WorkflowCriticSeverity>,
}

pub fn workflow_critic_result_schema() -> Schema {
    object([
        ("acceptanceGaps", string_list_default()),
        ("reasoning", string().default_("")),
        (
            "reopenProposals",
            array(workflow_critic_reopen_proposal_schema()).default_(empty_array()),
        ),
        ("verdict", enum_(&["pass", "fail"])),
    ])
}

string_enum!(
    /// `"pass" | "fail"`: the `verdict` of a critic result.
    WorkflowCriticVerdict {
        Pass = "pass",
        Fail = "fail",
    }
);

/// The type inferred from [`workflow_critic_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowCriticResult {
    #[serde(default)]
    pub acceptance_gaps: Vec<String>,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub reopen_proposals: Vec<WorkflowCriticReopenProposal>,
    pub verdict: WorkflowCriticVerdict,
}

pub fn workflow_run_snapshot_schema() -> Schema {
    object([
        (
            "activities",
            array(workflow_activity_snapshot_schema()).default_(empty_array()),
        ),
        ("artifacts", array(workflow_artifact_schema())),
        ("completedAt", string().optional()),
        ("createdAt", string()),
        ("currentPhase", workflow_phase_id_schema().optional()),
        ("cwd", string()),
        ("definitionId", string().min(1).optional()),
        ("definitionVersion", string().min(1).optional()),
        ("graph", workflow_graph_schema()),
        ("kind", workflow_kind_schema()),
        ("phaseOrder", array(workflow_phase_id_schema())),
        ("phases", array(workflow_phase_snapshot_schema())),
        ("failure", workflow_failure_schema().optional()),
        ("pauseReason", string().optional()),
        ("reportPath", string().optional()),
        (
            "recoveryActions",
            array(workflow_recovery_action_schema()).default_(empty_array()),
        ),
        ("runId", string()),
        ("schemaVersion", literal(1)),
        ("sessionId", string().optional()),
        (
            "sessionLinks",
            array(workflow_session_link_schema()).default_(empty_array()),
        ),
        ("startedAt", string().optional()),
        ("status", workflow_run_status_schema()),
        ("strategy", workflow_strategy_schema()),
        ("task", string()),
        ("traceId", string().optional()),
        ("updatedAt", string()),
    ])
}

/// The `schemaVersion: 1` literal of [`WorkflowRunSnapshot`] and the graph meta record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorkflowSchemaVersion {
    /// `1`
    #[default]
    V1,
}

impl Serialize for WorkflowSchemaVersion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(1)
    }
}

impl<'de> Deserialize<'de> for WorkflowSchemaVersion {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u8::deserialize(deserializer)? {
            1 => Ok(WorkflowSchemaVersion::V1),
            other => Err(serde::de::Error::custom(format!(
                "invalid workflow schema version {other}"
            ))),
        }
    }
}

/// The type inferred from [`workflow_run_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunSnapshot {
    #[serde(default)]
    pub activities: Vec<WorkflowActivitySnapshot>,
    pub artifacts: Vec<WorkflowArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<WorkflowPhaseId>,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_version: Option<String>,
    pub graph: WorkflowGraph,
    pub kind: WorkflowKind,
    pub phase_order: Vec<WorkflowPhaseId>,
    pub phases: Vec<WorkflowPhaseSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<WorkflowFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_path: Option<String>,
    #[serde(default)]
    pub recovery_actions: Vec<WorkflowRecoveryAction>,
    pub run_id: String,
    pub schema_version: WorkflowSchemaVersion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub session_links: Vec<WorkflowSessionLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    pub status: WorkflowRunStatus,
    pub strategy: WorkflowStrategy,
    pub task: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    pub updated_at: String,
}

pub fn expert_workflow_run_snapshot_schema() -> Schema {
    workflow_run_snapshot_schema()
}

pub type ExpertWorkflowRunSnapshot = WorkflowRunSnapshot;

pub fn workflow_event_type_schema() -> Schema {
    enum_(&[
        "run_started",
        "run_completed",
        "run_failed",
        "workflow_paused",
        "workflow_retry_started",
        "workflow_session_linked",
        "run_cancelled",
        "phase_started",
        "phase_completed",
        "phase_failed",
        "artifact_written",
        "graph_updated",
        "node_started",
        "node_completed",
        "node_failed",
        "frontier_changed",
        "executor_paused",
        "executor_completed",
        "planner_started",
        "planner_completed",
        "planner_failed",
        "graph_expanded",
        "collection_exhausted",
        "critic_started",
        "critic_passed",
        "critic_failed",
        "node_reopened",
        "critic_iteration_limit_reached",
    ])
}

string_enum!(
    /// The type inferred from [`workflow_event_type_schema`].
    WorkflowEventType {
        RunStarted = "run_started",
        RunCompleted = "run_completed",
        RunFailed = "run_failed",
        WorkflowPaused = "workflow_paused",
        WorkflowRetryStarted = "workflow_retry_started",
        WorkflowSessionLinked = "workflow_session_linked",
        RunCancelled = "run_cancelled",
        PhaseStarted = "phase_started",
        PhaseCompleted = "phase_completed",
        PhaseFailed = "phase_failed",
        ArtifactWritten = "artifact_written",
        GraphUpdated = "graph_updated",
        NodeStarted = "node_started",
        NodeCompleted = "node_completed",
        NodeFailed = "node_failed",
        FrontierChanged = "frontier_changed",
        ExecutorPaused = "executor_paused",
        ExecutorCompleted = "executor_completed",
        PlannerStarted = "planner_started",
        PlannerCompleted = "planner_completed",
        PlannerFailed = "planner_failed",
        GraphExpanded = "graph_expanded",
        CollectionExhausted = "collection_exhausted",
        CriticStarted = "critic_started",
        CriticPassed = "critic_passed",
        CriticFailed = "critic_failed",
        NodeReopened = "node_reopened",
        CriticIterationLimitReached = "critic_iteration_limit_reached",
    }
);

pub fn workflow_event_schema() -> Schema {
    object([
        ("kind", workflow_kind_schema()),
        ("message", string().optional()),
        ("nodeId", string().optional()),
        ("payload", record(string(), unknown()).optional()),
        ("phase", workflow_phase_id_schema().optional()),
        ("runId", string()),
        ("timestamp", string()),
        ("type", workflow_event_type_schema()),
    ])
}

/// The type inferred from [`workflow_event_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEvent {
    pub kind: WorkflowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    pub run_id: String,
    pub timestamp: String,
    #[serde(rename = "type")]
    pub type_: WorkflowEventType,
}

pub fn workflow_graph_record_schema() -> Schema {
    discriminated_union(
        "recordType",
        vec![
            object([
                ("recordType", literal("meta")),
                ("createdAt", string()),
                ("definitionId", string().min(1).optional()),
                ("definitionVersion", string().min(1).optional()),
                ("phaseOrder", array(workflow_phase_id_schema())),
                ("runId", string()),
                ("schemaVersion", literal(1)),
                ("strategy", workflow_strategy_schema()),
            ]),
            object([
                ("recordType", literal("node")),
                ("node", workflow_graph_node_schema()),
                ("runId", string()),
                ("timestamp", string()),
            ]),
            object([
                ("recordType", literal("edge")),
                ("edge", workflow_graph_edge_schema()),
                ("runId", string()),
                ("timestamp", string()),
            ]),
            object([
                ("recordType", literal("collection")),
                ("collection", workflow_graph_collection_schema()),
                ("runId", string()),
                ("timestamp", string()),
            ]),
            object([
                ("collectionId", string().optional()),
                ("edgeIds", array(string()).optional()),
                ("recordType", literal("op")),
                ("nodeId", string().optional()),
                ("nodeIds", array(string()).optional()),
                ("phase", workflow_phase_id_schema().optional()),
                ("payload", record(string(), unknown()).optional()),
                ("runId", string()),
                ("status", workflow_node_status_schema().optional()),
                ("timestamp", string()),
                ("type", string()),
            ]),
        ],
    )
}

literal_enum!(
    /// `recordType: "meta"`.
    MetaRecordType = "meta"
);
literal_enum!(
    /// `recordType: "node"`.
    NodeRecordType = "node"
);
literal_enum!(
    /// `recordType: "edge"`.
    EdgeRecordType = "edge"
);
literal_enum!(
    /// `recordType: "collection"`.
    CollectionRecordType = "collection"
);
literal_enum!(
    /// `recordType: "op"`.
    OpRecordType = "op"
);

/// The `meta` record of a graph log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphMetaRecord {
    pub record_type: MetaRecordType,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_version: Option<String>,
    pub phase_order: Vec<WorkflowPhaseId>,
    pub run_id: String,
    pub schema_version: WorkflowSchemaVersion,
    pub strategy: WorkflowStrategy,
}

/// The `node` record of a graph log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphNodeRecord {
    pub record_type: NodeRecordType,
    pub node: WorkflowGraphNode,
    pub run_id: String,
    pub timestamp: String,
}

/// The `edge` record of a graph log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphEdgeRecord {
    pub record_type: EdgeRecordType,
    pub edge: WorkflowGraphEdge,
    pub run_id: String,
    pub timestamp: String,
}

/// The `collection` record of a graph log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphCollectionRecord {
    pub record_type: CollectionRecordType,
    pub collection: WorkflowGraphCollection,
    pub run_id: String,
    pub timestamp: String,
}

/// The `op` record of a graph log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraphOpRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_ids: Option<Vec<String>>,
    pub record_type: OpRecordType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkflowPhaseId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Map<String, Value>>,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<WorkflowNodeStatus>,
    pub timestamp: String,
    #[serde(rename = "type")]
    pub type_: String,
}

/// The type inferred from [`workflow_graph_record_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkflowGraphRecord {
    Meta(WorkflowGraphMetaRecord),
    Node(WorkflowGraphNodeRecord),
    Edge(WorkflowGraphEdgeRecord),
    Collection(WorkflowGraphCollectionRecord),
    Op(WorkflowGraphOpRecord),
}

pub fn workflow_scheduler_derived_node_schema() -> Schema {
    object([
        ("blockedBy", array(string())),
        ("collectionIds", string_list_default()),
        ("incoming", array(string())),
        ("node", workflow_graph_node_schema()),
        ("outgoing", array(string())),
        ("ready", boolean()),
    ])
}

/// The type inferred from [`workflow_scheduler_derived_node_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchedulerDerivedNode {
    pub blocked_by: Vec<String>,
    #[serde(default)]
    pub collection_ids: Vec<String>,
    pub incoming: Vec<String>,
    pub node: WorkflowGraphNode,
    pub outgoing: Vec<String>,
    pub ready: bool,
}

pub fn workflow_scheduler_collection_state_schema() -> Schema {
    object([
        ("activeNodeIds", array(string())),
        ("collection", workflow_graph_collection_schema()),
        ("completedNodeIds", array(string())),
        ("errorCount", nonnegative_int()),
        ("exhausted", boolean()),
        ("failedNodeIds", array(string())),
        ("frontier", nonnegative_int()),
        ("frontierTarget", positive_int().optional()),
        ("pendingNodeIds", array(string())),
        ("plannerRuns", nonnegative_int()),
        ("readyNodeIds", array(string())),
        ("status", workflow_graph_collection_status_schema()),
    ])
}

/// The type inferred from [`workflow_scheduler_collection_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchedulerCollectionState {
    pub active_node_ids: Vec<String>,
    pub collection: WorkflowGraphCollection,
    pub completed_node_ids: Vec<String>,
    pub error_count: i64,
    pub exhausted: bool,
    pub failed_node_ids: Vec<String>,
    pub frontier: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontier_target: Option<i64>,
    pub pending_node_ids: Vec<String>,
    pub planner_runs: i64,
    pub ready_node_ids: Vec<String>,
    pub status: WorkflowGraphCollectionStatus,
}

pub fn workflow_scheduler_active_activity_schema() -> Schema {
    object([
        ("activityId", string()),
        ("nodeId", string().optional()),
        ("phase", workflow_phase_id_schema()),
        ("sessionId", string().optional()),
        ("traceId", string().optional()),
        ("turnId", string().optional()),
    ])
}

/// The type inferred from [`workflow_scheduler_active_activity_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchedulerActiveActivity {
    pub activity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    pub phase: WorkflowPhaseId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

pub fn workflow_scheduler_state_schema() -> Schema {
    object([
        (
            "activeActivities",
            array(workflow_scheduler_active_activity_schema()),
        ),
        ("activeChildSessionIds", array(string())),
        ("activeNodeIds", array(string())),
        (
            "blockedNodes",
            array(object([
                ("blockedBy", array(string())),
                ("nodeId", string()),
            ])),
        ),
        (
            "counts",
            object([
                ("active", nonnegative_int()),
                ("blocked", nonnegative_int()),
                ("completed", nonnegative_int()),
                ("failed", nonnegative_int()),
                ("pending", nonnegative_int()),
                ("ready", nonnegative_int()),
                ("total", nonnegative_int()),
            ]),
        ),
        (
            "collectionStates",
            array(workflow_scheduler_collection_state_schema()).default_(empty_array()),
        ),
        ("nodes", array(workflow_scheduler_derived_node_schema())),
        ("readyNodeIds", array(string())),
    ])
}

/// One of the `blockedNodes` of [`WorkflowSchedulerState`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchedulerBlockedNode {
    pub blocked_by: Vec<String>,
    pub node_id: String,
}

/// The `counts` of [`WorkflowSchedulerState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkflowSchedulerCounts {
    pub active: i64,
    pub blocked: i64,
    pub completed: i64,
    pub failed: i64,
    pub pending: i64,
    pub ready: i64,
    pub total: i64,
}

/// The type inferred from [`workflow_scheduler_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchedulerState {
    pub active_activities: Vec<WorkflowSchedulerActiveActivity>,
    pub active_child_session_ids: Vec<String>,
    pub active_node_ids: Vec<String>,
    pub blocked_nodes: Vec<WorkflowSchedulerBlockedNode>,
    pub counts: WorkflowSchedulerCounts,
    #[serde(default)]
    pub collection_states: Vec<WorkflowSchedulerCollectionState>,
    pub nodes: Vec<WorkflowSchedulerDerivedNode>,
    pub ready_node_ids: Vec<String>,
}

/// `TERMINAL_DEPENDENCY_STATUSES`: a dependency in one of these states no longer blocks.
const TERMINAL_DEPENDENCY_STATUSES: [WorkflowNodeStatus; 4] = [
    WorkflowNodeStatus::Cancelled,
    WorkflowNodeStatus::Completed,
    WorkflowNodeStatus::Failed,
    WorkflowNodeStatus::Skipped,
];

/// `[...new Set(items)]`: the items without repeats, in first-seen order.
fn unique(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}

fn count_i64(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// `deriveWorkflowSchedulerState(graph)`: which nodes are ready, blocked and active, per node,
/// per collection and in total.
pub fn derive_workflow_scheduler_state(graph: &WorkflowGraph) -> WorkflowSchedulerState {
    let mut nodes_by_id: HashMap<&str, &WorkflowGraphNode> = HashMap::new();
    let mut incoming_by_id: HashMap<String, Vec<String>> = HashMap::new();
    let mut outgoing_by_id: HashMap<String, Vec<String>> = HashMap::new();
    for node in &graph.nodes {
        nodes_by_id.insert(&node.id, node);
        incoming_by_id.insert(node.id.clone(), node.depends_on.clone());
        outgoing_by_id.insert(node.id.clone(), Vec::new());
    }
    for edge in &graph.edges {
        incoming_by_id
            .entry(edge.to.clone())
            .or_default()
            .push(edge.from.clone());
        outgoing_by_id
            .entry(edge.from.clone())
            .or_default()
            .push(edge.to.clone());
    }

    let collections: &[WorkflowGraphCollection] = graph.collections.as_deref().unwrap_or(&[]);
    let mut collection_ids_by_node_id: HashMap<String, Vec<String>> = HashMap::new();
    for collection in collections {
        for node_id in collection.node_ids.iter().flatten() {
            collection_ids_by_node_id
                .entry(node_id.clone())
                .or_default()
                .push(collection.collection_id.clone());
        }
    }
    for node in &graph.nodes {
        let Some(collection_id) = node.collection_id.as_deref().filter(|id| !id.is_empty()) else {
            continue;
        };
        let collection_ids = collection_ids_by_node_id
            .entry(node.id.clone())
            .or_default();
        if !collection_ids.iter().any(|id| id == collection_id) {
            collection_ids.push(collection_id.to_string());
        }
    }

    let status_of = |node_id: &str| nodes_by_id.get(node_id).map(|node| node.status);
    let nodes: Vec<WorkflowSchedulerDerivedNode> = graph
        .nodes
        .iter()
        .map(|node| {
            let incoming = unique(incoming_by_id.get(&node.id).cloned().unwrap_or_default());
            let blocked_by: Vec<String> = incoming
                .iter()
                .filter(|dependency_id| {
                    !status_of(dependency_id)
                        .is_some_and(|status| TERMINAL_DEPENDENCY_STATUSES.contains(&status))
                })
                .cloned()
                .collect();
            WorkflowSchedulerDerivedNode {
                ready: node.status == WorkflowNodeStatus::Pending && blocked_by.is_empty(),
                blocked_by,
                collection_ids: collection_ids_by_node_id
                    .get(&node.id)
                    .cloned()
                    .unwrap_or_default(),
                incoming,
                node: node.clone(),
                outgoing: unique(outgoing_by_id.get(&node.id).cloned().unwrap_or_default()),
            }
        })
        .collect();

    let ids_where = |predicate: &dyn Fn(&WorkflowSchedulerDerivedNode) -> bool| -> Vec<String> {
        nodes
            .iter()
            .filter(|entry| predicate(entry))
            .map(|entry| entry.node.id.clone())
            .collect()
    };
    let active_node_ids = ids_where(&|entry| entry.node.status == WorkflowNodeStatus::Active);
    let blocked_nodes: Vec<WorkflowSchedulerBlockedNode> = nodes
        .iter()
        .filter(|entry| {
            entry.node.status == WorkflowNodeStatus::Pending && !entry.blocked_by.is_empty()
        })
        .map(|entry| WorkflowSchedulerBlockedNode {
            blocked_by: entry.blocked_by.clone(),
            node_id: entry.node.id.clone(),
        })
        .collect();
    let ready_node_ids = ids_where(&|entry| entry.ready);

    let collection_states: Vec<WorkflowSchedulerCollectionState> = collections
        .iter()
        .map(|collection| {
            let node_ids = unique(
                collection.node_ids.iter().flatten().cloned().chain(
                    graph
                        .nodes
                        .iter()
                        .filter(|node| {
                            node.collection_id.as_deref() == Some(collection.collection_id.as_str())
                        })
                        .map(|node| node.id.clone()),
                ),
            );
            let with_status = |status: WorkflowNodeStatus| -> Vec<String> {
                node_ids
                    .iter()
                    .filter(|node_id| status_of(node_id) == Some(status))
                    .cloned()
                    .collect()
            };
            let active = with_status(WorkflowNodeStatus::Active);
            let pending = with_status(WorkflowNodeStatus::Pending);
            WorkflowSchedulerCollectionState {
                frontier: count_i64(active.len() + pending.len()),
                active_node_ids: active,
                collection: collection.clone(),
                completed_node_ids: with_status(WorkflowNodeStatus::Completed),
                error_count: collection.error_count.unwrap_or(0),
                exhausted: collection.exhausted.unwrap_or(false),
                failed_node_ids: with_status(WorkflowNodeStatus::Failed),
                frontier_target: collection.frontier_target,
                pending_node_ids: pending,
                planner_runs: collection.planner_runs.unwrap_or(0),
                ready_node_ids: ready_node_ids
                    .iter()
                    .filter(|node_id| node_ids.contains(node_id))
                    .cloned()
                    .collect(),
                status: collection
                    .status
                    .unwrap_or(WorkflowGraphCollectionStatus::Active),
            }
        })
        .collect();

    let with_node_status = |status: WorkflowNodeStatus| {
        count_i64(
            nodes
                .iter()
                .filter(|entry| entry.node.status == status)
                .count(),
        )
    };
    let counts = WorkflowSchedulerCounts {
        active: count_i64(active_node_ids.len()),
        blocked: count_i64(blocked_nodes.len()),
        completed: with_node_status(WorkflowNodeStatus::Completed),
        failed: with_node_status(WorkflowNodeStatus::Failed),
        pending: with_node_status(WorkflowNodeStatus::Pending),
        ready: count_i64(ready_node_ids.len()),
        total: count_i64(nodes.len()),
    };

    WorkflowSchedulerState {
        active_activities: Vec::new(),
        active_child_session_ids: Vec::new(),
        active_node_ids,
        blocked_nodes,
        counts,
        collection_states,
        nodes,
        ready_node_ids,
    }
}

/// A truthy optional string (`activity.x ? {...} : {}` skips `""`).
fn truthy(value: &Option<String>) -> Option<String> {
    value.as_ref().filter(|text| !text.is_empty()).cloned()
}

/// `deriveWorkflowRunSchedulerState(snapshot)`: the graph's scheduler state plus the active
/// activities of the run and their child sessions.
pub fn derive_workflow_run_scheduler_state(
    snapshot: &WorkflowRunSnapshot,
) -> WorkflowSchedulerState {
    let state = derive_workflow_scheduler_state(&snapshot.graph);
    let active_activities: Vec<WorkflowSchedulerActiveActivity> = snapshot
        .activities
        .iter()
        .filter(|activity| activity.status == WorkflowNodeStatus::Active)
        .map(|activity| WorkflowSchedulerActiveActivity {
            activity_id: activity.activity_id.clone(),
            node_id: truthy(&activity.node_id),
            phase: activity.phase.clone(),
            session_id: truthy(&activity.session_id),
            trace_id: truthy(&activity.trace_id),
            turn_id: truthy(&activity.turn_id),
        })
        .collect();
    WorkflowSchedulerState {
        active_child_session_ids: active_activities
            .iter()
            .filter_map(|activity| activity.session_id.clone())
            .collect(),
        active_activities,
        ..state
    }
}

/// `deriveWorkflowSessionLinks({ activities, runId })`: one session link per activity, the
/// attempt counted per phase, node (or phase) and activity kind.
pub fn derive_workflow_session_links(
    activities: &[WorkflowActivitySnapshot],
    run_id: &str,
) -> Vec<WorkflowSessionLink> {
    let mut attempt_by_scope: HashMap<String, i64> = HashMap::new();
    activities
        .iter()
        .map(|activity| {
            let node_scope = activity
                .node_id
                .clone()
                .unwrap_or_else(|| format!("phase:{}", activity.phase));
            let scope = [activity.phase.as_str(), &node_scope, activity.kind.as_str()].join(":");
            let attempt = attempt_by_scope.get(&scope).copied().unwrap_or(0) + 1;
            attempt_by_scope.insert(scope, attempt);
            WorkflowSessionLink {
                activity_id: activity.activity_id.clone(),
                attempt,
                completed_at: truthy(&activity.completed_at),
                kind: activity.kind,
                model: truthy(&activity.model),
                node_id: truthy(&activity.node_id),
                parent_session_id: truthy(&activity.parent_session_id),
                phase: activity.phase.clone(),
                run_id: run_id.to_string(),
                session_id: truthy(&activity.session_id),
                started_at: activity.started_at.clone(),
                status: workflow_session_link_status_from_activity(activity.status),
                trace_id: truthy(&activity.trace_id),
                turn_id: truthy(&activity.turn_id),
            }
        })
        .collect()
}

fn workflow_session_link_status_from_activity(
    status: WorkflowNodeStatus,
) -> WorkflowSessionLinkStatus {
    match status {
        WorkflowNodeStatus::Active => WorkflowSessionLinkStatus::Running,
        WorkflowNodeStatus::Completed => WorkflowSessionLinkStatus::Completed,
        WorkflowNodeStatus::Failed => WorkflowSessionLinkStatus::Failed,
        WorkflowNodeStatus::Cancelled | WorkflowNodeStatus::Skipped => {
            WorkflowSessionLinkStatus::Cancelled
        }
        WorkflowNodeStatus::Pending => WorkflowSessionLinkStatus::Starting,
    }
}

/// One row of [`WorkflowStorePort::list_runs`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunListItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    pub created_at: String,
    pub cwd: String,
    pub kind: WorkflowKind,
    pub run_id: String,
    pub status: WorkflowRunStatus,
    pub task: String,
    pub updated_at: String,
}

/// The `options` of [`WorkflowStorePort::list_runs`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkflowStoreListRunsOptions {
    pub cwd: Option<String>,
    pub kind: Option<WorkflowKind>,
    pub limit: Option<i64>,
}

/// The `options` of [`WorkflowStorePort::read_latest_run`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkflowStoreReadLatestRunOptions {
    pub cwd: Option<String>,
    pub kind: Option<WorkflowKind>,
}

/// Where [`WorkflowStorePort::write_artifact`] and [`WorkflowStorePort::write_report`] wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowWrittenFile {
    pub path: String,
    pub relative_path: String,
}

/// The store of workflow runs: event and graph logs, snapshots, artifacts and reports.
pub trait WorkflowStorePort: Send + Sync {
    fn append_event(&self, event: &WorkflowEvent, cancel: &CancelToken) -> Result<(), PortError>;
    fn append_graph_record(
        &self,
        run_id: &str,
        record: &WorkflowGraphRecord,
        cancel: &CancelToken,
    ) -> Result<(), PortError>;
    fn list_runs(
        &self,
        options: &WorkflowStoreListRunsOptions,
        cancel: &CancelToken,
    ) -> Result<Vec<WorkflowRunListItem>, PortError>;
    fn read_events(
        &self,
        run_id: &str,
        cancel: &CancelToken,
    ) -> Result<Vec<WorkflowEvent>, PortError>;
    fn read_latest_run(
        &self,
        options: &WorkflowStoreReadLatestRunOptions,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowRunSnapshot>, PortError>;
    fn read_run(
        &self,
        run_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowRunSnapshot>, PortError>;
    fn write_artifact(
        &self,
        run_id: &str,
        relative_path: &str,
        content: &str,
        cancel: &CancelToken,
    ) -> Result<WorkflowWrittenFile, PortError>;
    fn write_report(
        &self,
        run_id: &str,
        content: &str,
        cancel: &CancelToken,
    ) -> Result<WorkflowWrittenFile, PortError>;
    fn write_snapshot(
        &self,
        snapshot: &WorkflowRunSnapshot,
        cancel: &CancelToken,
    ) -> Result<(), PortError>;
}

/// The store of workflow definitions.
pub trait WorkflowDefinitionStorePort: Send + Sync {
    fn list_definitions(&self, cancel: &CancelToken) -> Result<Vec<WorkflowDefinition>, PortError>;
    fn read_definition(
        &self,
        definition_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowDefinition>, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::errors::index::parse_as;

    fn strategy() -> Value {
        json!({
            "clarify": { "confidenceThreshold": 0.8, "maxRounds": 3, "minRounds": 1 },
            "executor": {
                "drainingChangeHours": 1,
                "frontierTarget": 3,
                "maxConcurrentLoops": 2,
                "maxConsecutiveErrors": 3,
                "maxPlannerRuns": 10
            },
            "finalCritic": { "maxIterations": 3 },
            "reactLoop": { "maxRounds": 30 }
        })
    }

    fn graph(value: Value) -> WorkflowGraph {
        parse_as(&workflow_graph_schema(), &value).expect("valid graph")
    }

    #[test]
    fn the_strategy_writes_numbers_like_javascript() {
        let typed: WorkflowStrategy =
            parse_as(&workflow_strategy_schema(), &strategy()).expect("ok");
        assert_eq!(
            serde_json::to_value(&typed).expect("serializes"),
            strategy()
        );
    }

    #[test]
    fn validates_workflow_definitions_with_phase_order_and_behavior_metadata() {
        let value = json!({
            "definitionId": "audit",
            "definitionVersion": "1",
            "kind": "audit",
            "phaseOrder": ["inspect", "fix", "complete"],
            "phases": [
                { "description": "Inspect the workspace.", "phase": "inspect", "title": "Inspect" },
                { "behavior": "scheduled_graph", "description": "Run graph nodes.", "phase": "fix", "title": "Fix" },
                { "behavior": "complete", "description": "Write the report.", "phase": "complete", "title": "Complete" }
            ],
            "strategy": strategy(),
            "title": "Audit Workflow"
        });
        let definition: WorkflowDefinition =
            parse_as(&workflow_definition_schema(), &value).expect("valid");
        let behaviors: Vec<WorkflowPhaseBehavior> = definition
            .phases
            .iter()
            .map(|phase| phase.behavior)
            .collect();
        assert_eq!(
            behaviors,
            [
                WorkflowPhaseBehavior::Agent,
                WorkflowPhaseBehavior::ScheduledGraph,
                WorkflowPhaseBehavior::Complete
            ]
        );
        assert_eq!(definition.definition_id, "audit");
        assert_eq!(definition.definition_version, "1");

        let mut unknown_phase = serde_json::to_value(&definition).expect("serializes");
        unknown_phase["phaseOrder"] = json!(["inspect", "missing", "complete"]);
        let error = zc_schema::zod3::parse(&workflow_definition_schema(), &unknown_phase)
            .expect_err("unknown phase");
        let messages: Vec<&str> = error.issues.iter().map(|i| i.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "Workflow phaseOrder references unknown phase: missing",
                "Workflow phase definition is missing from phaseOrder: fix"
            ]
        );
        assert_eq!(error.issues[0].path_string(), "phaseOrder");
    }

    #[test]
    fn derives_ready_and_blocked_workflow_graph_nodes_from_dependencies() {
        let state = derive_workflow_scheduler_state(&graph(json!({
            "edges": [{ "from": "plan", "to": "exec" }],
            "nodes": [
                { "dependsOn": [], "id": "plan", "kind": "phase", "status": "completed", "title": "Plan" },
                { "dependsOn": ["plan"], "id": "exec", "kind": "phase", "status": "pending", "title": "Exec" },
                { "dependsOn": ["missing"], "id": "critic", "kind": "phase", "status": "pending", "title": "Critic" }
            ]
        })));
        assert_eq!(state.ready_node_ids, ["exec"]);
        assert_eq!(
            state.blocked_nodes,
            [WorkflowSchedulerBlockedNode {
                blocked_by: vec!["missing".to_string()],
                node_id: "critic".to_string()
            }]
        );
        assert_eq!(state.counts.blocked, 1);
        assert_eq!(state.counts.completed, 1);
        assert_eq!(state.counts.pending, 2);
        assert_eq!(state.counts.ready, 1);
        assert_eq!(state.counts.total, 3);
        // The exec node depends on plan twice (dependsOn and the edge): counted once.
        assert_eq!(state.nodes[1].incoming, ["plan"]);
        let reparsed: WorkflowSchedulerState = parse_as(
            &workflow_scheduler_state_schema(),
            &serde_json::to_value(&state).expect("serializes"),
        )
        .expect("valid state");
        assert_eq!(reparsed.ready_node_ids, ["exec"]);
    }

    #[test]
    fn derives_collection_frontier_and_ready_state() {
        let state = derive_workflow_scheduler_state(&graph(json!({
            "collections": [{
                "collectionId": "research",
                "explorable": true,
                "frontierTarget": 2,
                "nodeIds": ["scan", "inspect"],
                "plannerRuns": 1
            }],
            "edges": [{ "from": "scan", "to": "inspect" }],
            "nodes": [
                { "collectionId": "research", "dependsOn": [], "id": "scan", "kind": "task", "status": "completed", "title": "Scan" },
                { "collectionId": "research", "dependsOn": ["scan"], "id": "inspect", "kind": "task", "status": "pending", "title": "Inspect" }
            ]
        })));
        assert_eq!(state.ready_node_ids, ["inspect"]);
        let collection = &state.collection_states[0];
        assert!(collection.active_node_ids.is_empty());
        assert_eq!(collection.completed_node_ids, ["scan"]);
        assert_eq!(collection.frontier, 1);
        assert_eq!(collection.frontier_target, Some(2));
        assert_eq!(collection.pending_node_ids, ["inspect"]);
        assert_eq!(collection.planner_runs, 1);
        assert_eq!(collection.ready_node_ids, ["inspect"]);
        assert_eq!(collection.status, WorkflowGraphCollectionStatus::Active);
        let inspect = state.nodes.iter().find(|entry| entry.node.id == "inspect");
        assert_eq!(
            inspect.map(|entry| entry.collection_ids.clone()),
            Some(vec!["research".into()])
        );
        let reparsed: WorkflowSchedulerState = parse_as(
            &workflow_scheduler_state_schema(),
            &serde_json::to_value(&state).expect("serializes"),
        )
        .expect("valid state");
        assert_eq!(reparsed.collection_states.len(), 1);
    }

    fn snapshot(activities: Value, node_status: &str, run_id: &str) -> WorkflowRunSnapshot {
        parse_as(
            &workflow_run_snapshot_schema(),
            &json!({
                "activities": activities,
                "artifacts": [],
                "createdAt": "2026-05-06T00:00:00.000Z",
                "cwd": "/repo",
                "graph": {
                    "edges": [],
                    "nodes": [{ "dependsOn": [], "id": "task:scan", "kind": "task", "status": node_status, "title": "Scan" }]
                },
                "kind": "audit",
                "phaseOrder": ["exec"],
                "phases": [{ "phase": "exec", "status": node_status }],
                "runId": run_id,
                "schemaVersion": 1,
                "status": "running",
                "strategy": strategy(),
                "task": "audit workflow state",
                "updatedAt": "2026-05-06T00:00:01.000Z"
            }),
        )
        .expect("valid snapshot")
    }

    #[test]
    fn keeps_workflow_run_contracts_generic_while_preserving_the_expert_alias() {
        let parsed = snapshot(json!([]), "pending", "wf_audit_test");
        assert_eq!(parsed.kind, "audit");
        assert!(parsed.session_links.is_empty());
        let value = serde_json::to_value(&parsed).expect("serializes");
        assert!(
            zc_schema::zod3::safe_parse(&expert_workflow_run_snapshot_schema(), &value).success
        );
    }

    #[test]
    fn derives_active_child_sessions_from_workflow_run_activities() {
        let parsed = snapshot(
            json!([{
                "activityId": "act-running",
                "inputArtifactPaths": [],
                "kind": "agent_session",
                "nodeId": "task:scan",
                "outputArtifactPaths": [],
                "phase": "exec",
                "sessionId": "sess-child",
                "startedAt": "2026-05-06T00:00:00.000Z",
                "status": "active",
                "traceId": "trace-child"
            }]),
            "active",
            "wf_scheduler_detail",
        );
        let state = derive_workflow_run_scheduler_state(&parsed);
        assert_eq!(state.active_child_session_ids, ["sess-child"]);
        assert_eq!(
            serde_json::to_string(&state.active_activities).expect("serializes"),
            r#"[{"activityId":"act-running","nodeId":"task:scan","phase":"exec","sessionId":"sess-child","traceId":"trace-child"}]"#
        );
    }

    #[test]
    fn derives_workflow_session_links_from_activity_attempts() {
        let parsed = snapshot(
            json!([
                {
                    "activityId": "act-1",
                    "completedAt": "2026-05-06T00:00:02.000Z",
                    "kind": "agent_session",
                    "model": "zai/glm-main",
                    "nodeId": "task:scan",
                    "phase": "exec",
                    "sessionId": "sess-1",
                    "startedAt": "2026-05-06T00:00:00.000Z",
                    "status": "failed"
                },
                {
                    "activityId": "act-2",
                    "completedAt": "2026-05-06T00:00:04.000Z",
                    "kind": "agent_session",
                    "model": "deepseek/deepseek-v4-pro",
                    "nodeId": "task:scan",
                    "phase": "exec",
                    "sessionId": "sess-2",
                    "startedAt": "2026-05-06T00:00:03.000Z",
                    "status": "completed"
                }
            ]),
            "completed",
            "wf_links",
        );
        let links = derive_workflow_session_links(&parsed.activities, &parsed.run_id);
        assert_eq!(links.len(), 2);
        assert_eq!((links[0].attempt, links[1].attempt), (1, 2));
        assert_eq!(links[0].model.as_deref(), Some("zai/glm-main"));
        assert_eq!(links[0].status, WorkflowSessionLinkStatus::Failed);
        assert_eq!(links[1].session_id.as_deref(), Some("sess-2"));
        assert_eq!(links[1].status, WorkflowSessionLinkStatus::Completed);
        assert_eq!(links[1].run_id, "wf_links");
    }

    #[test]
    fn prompt_updates_need_one_of_the_three_texts() {
        let schema = workflow_node_prompt_update_schema();
        assert!(zc_schema::zod3::safe_parse(&schema, &json!({ "id": "a", "title": "t" })).success);
        let error = zc_schema::zod3::parse(&schema, &json!({ "id": "a" })).expect_err("empty");
        assert_eq!(
            error.issues[0].message,
            "Workflow node prompt update must include prompt, description, or title"
        );
    }

    #[test]
    fn graph_records_keep_their_declared_key_order() {
        let op = json!({
            "edgeIds": ["e1"],
            "recordType": "op",
            "runId": "r",
            "timestamp": "t",
            "type": "remove"
        });
        let record: WorkflowGraphRecord =
            parse_as(&workflow_graph_record_schema(), &op).expect("valid op");
        assert!(matches!(record, WorkflowGraphRecord::Op(_)));
        assert_eq!(serde_json::to_value(&record).expect("serializes"), op);
        let edge = json!({ "recordType": "edge", "edge": { "from": "a", "to": "b" }, "runId": "r", "timestamp": "t" });
        let record: WorkflowGraphRecord =
            parse_as(&workflow_graph_record_schema(), &edge).expect("valid edge");
        assert!(matches!(record, WorkflowGraphRecord::Edge(_)));
    }
}
