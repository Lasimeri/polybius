//! Port of `apps/zcode-cli/packages/contracts/src/workflow/script.ts`: the contracts of the
//! script workflows (the workflows written as a TypeScript script run by the sandbox): the
//! metadata block of a script, the options of one `agent()` call, the records the session store
//! keeps for definitions, runs, activities, events and task links, and the store port.
//!
//! Differences from the TypeScript:
//! - Schema constants are functions (`workflow_script_meta_schema()`); the types the schemas infer
//!   are structs and enums with the TypeScript names.
//! - `ScriptWorkflowStorePort` is a blocking trait (docs/PORTING.md section 5); its methods return
//!   [`PortError`] and take the inline `input` objects of the TypeScript as named structs
//!   ([`AppendScriptWorkflowEventInput`], [`FindCachedScriptWorkflowActivityInput`],
//!   [`ListScriptWorkflowActivitiesInput`], [`ListScriptWorkflowEventsInput`],
//!   [`ListScriptWorkflowRunsInput`]). `X | null` results are `Option<X>`.
//! - A field typed `unknown` and optional (`args`, `failure`, `result`, `error`, `payload`) is
//!   `Maybe<Value>`, so that an absent key and a JSON `null` stay two different values; a field
//!   typed `T | null` and optional in an update input (`completedAt`, `startedAt`,
//!   `currentPhase`, `childSessionId`) is `Maybe<T>` too, because `null` means "clear" there.
//! - Epoch milliseconds, counts and token totals are `i64`.
//! - The string-literal unions are enums; the `as const` arrays of statuses stay string arrays
//!   next to them. `kind: "script"` is the one-value enum [`ScriptWorkflowRunKind`].
//! - [`ScriptWorkflowRunStats`] keeps the key order of the interface (`toolCalls` before
//!   `tokens`, which is also what the producers write); the schema lists `tokens` first, which
//!   only matters for the order of the parsed output.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_json::Maybe;
use zc_schema::{
    IssueSpec, PathSegment, Schema, array, enum_, number, object, record, string, unknown,
};

use crate::interfaces::session_port::PortError;
use crate::interfaces::shared::SessionId;

const MAX_WORKFLOW_AGENT_TOOLS: usize = 128;
const MAX_WORKFLOW_AGENT_SKILLS: usize = 64;
const MAX_WORKFLOW_AGENT_TURNS: i64 = 200;
const MAX_WORKFLOW_AGENT_TIMEOUT_MS: i64 = 86_400_000;

/// `WorkflowScriptPhaseMetaSchema`: one phase of the `meta` block of a script.
pub fn workflow_script_phase_meta_schema() -> Schema {
    object([
        ("detail", string().min(1).optional()),
        ("model", string().min(1).optional()),
        ("title", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`workflow_script_phase_meta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowScriptPhaseMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub title: String,
}

/// `WorkflowScriptMetaSchema`: the `meta` block of a script. Phase titles are unique.
pub fn workflow_script_meta_schema() -> Schema {
    object([
        ("description", string().min(1)),
        ("name", string().min(1)),
        (
            "phases",
            array(workflow_script_phase_meta_schema()).default_(json!([])),
        ),
        ("whenToUse", string().min(1).optional()),
    ])
    .strict()
    .super_refine(|meta, context| {
        let mut seen: HashSet<&str> = HashSet::new();
        let phases = meta
            .get("phases")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for (index, phase) in phases.iter().enumerate() {
            let title = phase
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if seen.insert(title) {
                continue;
            }
            context.add_issue(
                IssueSpec::custom(format!("Duplicate workflow phase title: {title}")).path(vec![
                    PathSegment::Key("phases".to_string()),
                    PathSegment::Index(index),
                    PathSegment::Key("title".to_string()),
                ]),
            );
        }
    })
}

/// The type inferred from [`workflow_script_meta_schema`] (`phases` defaults to the empty list).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowScriptMeta {
    pub description: String,
    pub name: String,
    #[serde(default)]
    pub phases: Vec<WorkflowScriptPhaseMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
}

/// `WorkflowAgentIsolationSchema`.
pub fn workflow_agent_isolation_schema() -> Schema {
    enum_(&["worktree"])
}

/// `"worktree"`: where an agent call runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowAgentIsolation {
    /// `"worktree"`
    #[serde(rename = "worktree")]
    Worktree,
}

/// `WorkflowAgentOptionsSchema`: the options of one `agent()` call.
pub fn workflow_agent_options_schema() -> Schema {
    object([
        ("agentType", string().min(1).optional()),
        ("instructions", string().min(1).optional()),
        ("isolation", workflow_agent_isolation_schema().optional()),
        ("label", string().min(1).optional()),
        (
            "maxTurns",
            number()
                .int()
                .positive()
                .max(MAX_WORKFLOW_AGENT_TURNS)
                .optional(),
        ),
        ("model", string().min(1).optional()),
        ("phase", string().min(1).optional()),
        ("schema", record(string(), unknown()).optional()),
        (
            "skills",
            array(string().min(1))
                .max(MAX_WORKFLOW_AGENT_SKILLS)
                .optional(),
        ),
        ("systemPrompt", string().min(1).optional()),
        (
            "timeoutMs",
            number()
                .int()
                .positive()
                .max(MAX_WORKFLOW_AGENT_TIMEOUT_MS)
                .optional(),
        ),
        (
            "tools",
            array(string().min(1))
                .max(MAX_WORKFLOW_AGENT_TOOLS)
                .optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`workflow_agent_options_schema`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowAgentOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<WorkflowAgentIsolation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
}

/// `WorkflowAgentCallInputSchema`: one `agent()` call as the engine records it.
pub fn workflow_agent_call_input_schema() -> Schema {
    object([
        ("callPath", string().min(1).optional()),
        ("phase", string().min(1).optional()),
        ("opts", workflow_agent_options_schema().optional()),
        ("prompt", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`workflow_agent_call_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowAgentCallInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opts: Option<WorkflowAgentOptions>,
    pub prompt: String,
}

/// `SCRIPT_WORKFLOW_RUN_STATUSES`.
pub const SCRIPT_WORKFLOW_RUN_STATUSES: [&str; 6] = [
    "pending",
    "running",
    "paused",
    "completed",
    "failed",
    "cancelled",
];

/// One of [`SCRIPT_WORKFLOW_RUN_STATUSES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScriptWorkflowRunStatus {
    /// `"pending"`
    #[serde(rename = "pending")]
    Pending,
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"paused"`
    #[serde(rename = "paused")]
    Paused,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
}

impl ScriptWorkflowRunStatus {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ScriptWorkflowRunStatus::Pending => "pending",
            ScriptWorkflowRunStatus::Running => "running",
            ScriptWorkflowRunStatus::Paused => "paused",
            ScriptWorkflowRunStatus::Completed => "completed",
            ScriptWorkflowRunStatus::Failed => "failed",
            ScriptWorkflowRunStatus::Cancelled => "cancelled",
        }
    }
}

/// `SCRIPT_WORKFLOW_ACTIVITY_STATUSES`.
pub const SCRIPT_WORKFLOW_ACTIVITY_STATUSES: [&str; 8] = [
    "queued",
    "running",
    "completed",
    "failed",
    "skipped",
    "cancelled",
    "cached",
    "lost",
];

/// One of [`SCRIPT_WORKFLOW_ACTIVITY_STATUSES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScriptWorkflowActivityStatus {
    /// `"queued"`
    #[serde(rename = "queued")]
    Queued,
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"skipped"`
    #[serde(rename = "skipped")]
    Skipped,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"cached"`
    #[serde(rename = "cached")]
    Cached,
    /// `"lost"`
    #[serde(rename = "lost")]
    Lost,
}

impl ScriptWorkflowActivityStatus {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ScriptWorkflowActivityStatus::Queued => "queued",
            ScriptWorkflowActivityStatus::Running => "running",
            ScriptWorkflowActivityStatus::Completed => "completed",
            ScriptWorkflowActivityStatus::Failed => "failed",
            ScriptWorkflowActivityStatus::Skipped => "skipped",
            ScriptWorkflowActivityStatus::Cancelled => "cancelled",
            ScriptWorkflowActivityStatus::Cached => "cached",
            ScriptWorkflowActivityStatus::Lost => "lost",
        }
    }
}

/// `"builtin" | "user"`: where a script workflow definition comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScriptWorkflowSource {
    /// `"builtin"`
    #[serde(rename = "builtin")]
    Builtin,
    /// `"user"`
    #[serde(rename = "user")]
    User,
}

/// `SCRIPT_WORKFLOW_DEFINITION_SCOPES`.
pub const SCRIPT_WORKFLOW_DEFINITION_SCOPES: [&str; 4] = ["builtin", "explicit", "project", "user"];

/// One of [`SCRIPT_WORKFLOW_DEFINITION_SCOPES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScriptWorkflowDefinitionScope {
    /// `"builtin"`
    #[serde(rename = "builtin")]
    Builtin,
    /// `"explicit"`
    #[serde(rename = "explicit")]
    Explicit,
    /// `"project"`
    #[serde(rename = "project")]
    Project,
    /// `"user"`
    #[serde(rename = "user")]
    User,
}

impl ScriptWorkflowDefinitionScope {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ScriptWorkflowDefinitionScope::Builtin => "builtin",
            ScriptWorkflowDefinitionScope::Explicit => "explicit",
            ScriptWorkflowDefinitionScope::Project => "project",
            ScriptWorkflowDefinitionScope::User => "user",
        }
    }
}

/// A stored script workflow definition (`ScriptWorkflowDefinitionRecord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptWorkflowDefinitionRecord {
    pub enabled: bool,
    pub id: String,
    pub meta: WorkflowScriptMeta,
    pub name: String,
    pub scope: ScriptWorkflowDefinitionScope,
    pub script_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    pub source: ScriptWorkflowSource,
    pub time_created: i64,
    pub time_updated: i64,
    pub trusted: bool,
}

/// The token counters of [`ScriptWorkflowRunStats`] (the inline `tokens` object).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScriptWorkflowRunStatsTokens {
    pub cache_read: i64,
    pub cache_write: i64,
    pub input: i64,
    pub output: i64,
    pub reasoning: i64,
    pub total: i64,
}

/// The counters of one script workflow run (`ScriptWorkflowRunStats`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScriptWorkflowRunStats {
    pub agent_calls: i64,
    pub cached_agent_calls: i64,
    pub failed_agent_calls: i64,
    pub tool_calls: i64,
    pub tokens: ScriptWorkflowRunStatsTokens,
}

/// `ScriptWorkflowRunStatsSchema`.
pub fn script_workflow_run_stats_schema() -> Schema {
    let count = || number().int().nonnegative();
    object([
        ("agentCalls", count()),
        ("cachedAgentCalls", count()),
        ("failedAgentCalls", count()),
        (
            "tokens",
            object([
                ("cacheRead", count()),
                ("cacheWrite", count()),
                ("input", count()),
                ("output", count()),
                ("reasoning", count()),
                ("total", count()),
            ])
            .strict(),
        ),
        ("toolCalls", count()),
    ])
    .strict()
}

/// The one value of `kind` of a [`ScriptWorkflowRunRecord`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ScriptWorkflowRunKind {
    /// `"script"`
    #[default]
    #[serde(rename = "script")]
    Script,
}

/// A stored script workflow run (`ScriptWorkflowRunRecord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptWorkflowRunRecord {
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub args: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args_hash: Option<String>,
    pub budget_spent: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_total: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<String>,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub failure: Maybe<Value>,
    pub id: String,
    pub kind: ScriptWorkflowRunKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    pub script_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<ScriptWorkflowRunStats>,
    pub status: ScriptWorkflowRunStatus,
    pub updated_at: i64,
}

/// `"agent" | "workflow" | "log" | "phase"`: the kind of a [`ScriptWorkflowActivityRecord`]
/// (`ScriptWorkflowActivityRecord["type"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScriptWorkflowActivityType {
    /// `"agent"`
    #[serde(rename = "agent")]
    Agent,
    /// `"workflow"`
    #[serde(rename = "workflow")]
    Workflow,
    /// `"log"`
    #[serde(rename = "log")]
    Log,
    /// `"phase"`
    #[serde(rename = "phase")]
    Phase,
}

/// One recorded call of a script workflow run (`ScriptWorkflowActivityRecord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptWorkflowActivityRecord {
    pub attempt: i64,
    pub call_index: i64,
    pub call_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub error: Maybe<Value>,
    pub id: String,
    pub input_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opts: Option<WorkflowAgentOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub result: Maybe<Value>,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    pub status: ScriptWorkflowActivityStatus,
    #[serde(rename = "type")]
    pub type_: ScriptWorkflowActivityType,
    pub updated_at: i64,
}

/// One event of a script workflow run (`ScriptWorkflowEventRecord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptWorkflowEventRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    pub created_at: i64,
    pub id: String,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub payload: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    pub run_id: String,
    pub sequence: i64,
    #[serde(rename = "type")]
    pub type_: String,
}

/// A link between a parent session and the child session of a task (`SessionTaskLinkRecord`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTaskLinkRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub child_session_id: SessionId,
    pub created_at: i64,
    pub depth: i64,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_link_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_workflow_run_id: Option<String>,
    pub status: String,
    pub updated_at: i64,
}

/// The input of [`ScriptWorkflowStorePort::upsert_script_workflow_definition`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertScriptWorkflowDefinitionInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    pub id: String,
    pub meta: WorkflowScriptMeta,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ScriptWorkflowDefinitionScope>,
    pub script_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    pub source: ScriptWorkflowSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted: Option<bool>,
}

/// The input of [`ScriptWorkflowStorePort::create_script_workflow_run`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateScriptWorkflowRunInput {
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub args: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_total: Option<i64>,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    pub script_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<ScriptWorkflowRunStats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ScriptWorkflowRunStatus>,
}

/// The input of [`ScriptWorkflowStorePort::update_script_workflow_run`]. A `null` clears the
/// field, an absent key leaves it as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateScriptWorkflowRunInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_spent: Option<i64>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub completed_at: Maybe<i64>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub current_phase: Maybe<String>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub failure: Maybe<Value>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub started_at: Maybe<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<ScriptWorkflowRunStats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ScriptWorkflowRunStatus>,
}

/// The input of [`ScriptWorkflowStorePort::create_script_workflow_activity`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateScriptWorkflowActivityInput {
    pub call_index: i64,
    pub call_path: String,
    pub id: String,
    pub input_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opts: Option<WorkflowAgentOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ScriptWorkflowActivityStatus>,
    #[serde(rename = "type")]
    pub type_: ScriptWorkflowActivityType,
}

/// The input of [`ScriptWorkflowStorePort::update_script_workflow_activity`]. A `null` clears
/// the field, an absent key leaves it as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateScriptWorkflowActivityInput {
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub child_session_id: Maybe<SessionId>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub completed_at: Maybe<i64>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub error: Maybe<Value>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub result: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub started_at: Maybe<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ScriptWorkflowActivityStatus>,
}

/// The input of [`ScriptWorkflowStorePort::create_session_task_link`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionTaskLinkInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub child_session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<i64>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_link_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_workflow_run_id: Option<String>,
    pub status: String,
}

/// The input of [`ScriptWorkflowStorePort::append_script_workflow_event`] (the inline object of
/// the TypeScript parameter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendScriptWorkflowEventInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<String>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub payload: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    pub run_id: String,
    #[serde(rename = "type")]
    pub type_: String,
}

/// The input of [`ScriptWorkflowStorePort::find_cached_script_workflow_activity`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindCachedScriptWorkflowActivityInput {
    pub call_path: String,
    pub input_hash: String,
    pub run_id: String,
}

/// The input of [`ScriptWorkflowStorePort::list_script_workflow_activities`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListScriptWorkflowActivitiesInput {
    pub run_id: String,
}

/// The input of [`ScriptWorkflowStorePort::list_script_workflow_events`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListScriptWorkflowEventsInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    pub run_id: String,
}

/// The input of [`ScriptWorkflowStorePort::list_script_workflow_runs`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListScriptWorkflowRunsInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statuses: Option<Vec<ScriptWorkflowRunStatus>>,
}

/// The session store of script workflows (`ScriptWorkflowStorePort`).
pub trait ScriptWorkflowStorePort: Send + Sync {
    /// Appends one event to a run.
    fn append_script_workflow_event(
        &self,
        input: AppendScriptWorkflowEventInput,
    ) -> Result<ScriptWorkflowEventRecord, PortError>;

    /// Records one activity (a call) of a run.
    fn create_script_workflow_activity(
        &self,
        input: CreateScriptWorkflowActivityInput,
    ) -> Result<ScriptWorkflowActivityRecord, PortError>;

    /// Records a new run.
    fn create_script_workflow_run(
        &self,
        input: CreateScriptWorkflowRunInput,
    ) -> Result<ScriptWorkflowRunRecord, PortError>;

    /// Links a child session to its parent.
    fn create_session_task_link(
        &self,
        input: CreateSessionTaskLinkInput,
    ) -> Result<SessionTaskLinkRecord, PortError>;

    /// The cached activity of a run with this call path and input hash (a resumed run replays
    /// it instead of calling the agent again).
    fn find_cached_script_workflow_activity(
        &self,
        input: FindCachedScriptWorkflowActivityInput,
    ) -> Result<Option<ScriptWorkflowActivityRecord>, PortError>;

    /// One run by id.
    fn get_script_workflow_run(
        &self,
        run_id: &str,
    ) -> Result<Option<ScriptWorkflowRunRecord>, PortError>;

    /// The activities of a run.
    fn list_script_workflow_activities(
        &self,
        input: ListScriptWorkflowActivitiesInput,
    ) -> Result<Vec<ScriptWorkflowActivityRecord>, PortError>;

    /// The events of a run.
    fn list_script_workflow_events(
        &self,
        input: ListScriptWorkflowEventsInput,
    ) -> Result<Vec<ScriptWorkflowEventRecord>, PortError>;

    /// The runs, optionally filtered by working directory and status.
    fn list_script_workflow_runs(
        &self,
        input: Option<ListScriptWorkflowRunsInput>,
    ) -> Result<Vec<ScriptWorkflowRunRecord>, PortError>;

    /// Inserts or updates a definition.
    fn upsert_script_workflow_definition(
        &self,
        input: UpsertScriptWorkflowDefinitionInput,
    ) -> Result<ScriptWorkflowDefinitionRecord, PortError>;

    /// Updates an activity.
    fn update_script_workflow_activity(
        &self,
        input: UpdateScriptWorkflowActivityInput,
    ) -> Result<ScriptWorkflowActivityRecord, PortError>;

    /// Updates a run.
    fn update_script_workflow_run(
        &self,
        input: UpdateScriptWorkflowRunInput,
    ) -> Result<ScriptWorkflowRunRecord, PortError>;
}

#[cfg(test)]
mod tests {
    use zc_schema::zod3;

    use super::*;

    /// What `schema.safeParse(input)` of the original gives: `ok <data>` or `err <issues>`, both
    /// as `JSON.stringify` writes them. Pinned with `./x js lanes/s02/probe.mjs script`.
    fn outcome(schema: &Schema, input: &Value) -> String {
        let result = zod3::safe_parse(schema, input);
        match (result.data, result.error) {
            (Some(data), _) => format!("ok\t{}", zc_json::stringify::to_string(&data)),
            (None, Some(error)) => {
                format!(
                    "err\t{}",
                    zc_json::stringify::to_string(&error.issues_json())
                )
            }
            (None, None) => "neither data nor error".to_string(),
        }
    }

    #[test]
    fn the_meta_block_defaults_phases_and_rejects_duplicate_titles() {
        let schema = workflow_script_meta_schema();
        let cases = [
            (
                json!({ "description": "d", "name": "n" }),
                r#"ok	{"description":"d","name":"n","phases":[]}"#,
            ),
            (
                json!({ "description": "d", "name": "n", "phases": [{ "title": "a" }, { "title": "b" }, { "title": "a" }, { "title": "b" }] }),
                r#"err	[{"code":"custom","message":"Duplicate workflow phase title: a","path":["phases",2,"title"]},{"code":"custom","message":"Duplicate workflow phase title: b","path":["phases",3,"title"]}]"#,
            ),
            (
                json!({ "description": "d", "name": "n", "extra": 1 }),
                r#"err	[{"code":"unrecognized_keys","keys":["extra"],"path":[],"message":"Unrecognized key(s) in object: 'extra'"}]"#,
            ),
            (
                json!({ "description": "d", "name": "" }),
                r#"err	[{"code":"too_small","minimum":1,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 1 character(s)","path":["name"]}]"#,
            ),
            (
                json!({ "description": "d", "name": "n", "whenToUse": "w", "phases": [{ "title": "a", "detail": "x", "model": "m" }] }),
                r#"ok	{"description":"d","name":"n","phases":[{"detail":"x","model":"m","title":"a"}],"whenToUse":"w"}"#,
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(outcome(&schema, &input), expected, "input {input}");
        }
    }

    #[test]
    fn agent_options_enforce_their_bounds() {
        let schema = workflow_agent_options_schema();
        let cases = [
            (json!({ "maxTurns": 200 }), r#"ok	{"maxTurns":200}"#),
            (
                json!({ "maxTurns": 201 }),
                r#"err	[{"code":"too_big","maximum":200,"type":"number","inclusive":true,"exact":false,"message":"Number must be less than or equal to 200","path":["maxTurns"]}]"#,
            ),
            (
                json!({ "timeoutMs": 86_400_001 }),
                r#"err	[{"code":"too_big","maximum":86400000,"type":"number","inclusive":true,"exact":false,"message":"Number must be less than or equal to 86400000","path":["timeoutMs"]}]"#,
            ),
            (
                json!({ "isolation": "worktree", "tools": ["a"] }),
                r#"ok	{"isolation":"worktree","tools":["a"]}"#,
            ),
            (
                json!({ "isolation": "tmp" }),
                r#"err	[{"received":"tmp","code":"invalid_enum_value","options":["worktree"],"path":["isolation"],"message":"Invalid enum value. Expected 'worktree', received 'tmp'"}]"#,
            ),
            (
                json!({ "skills": [""] }),
                r#"err	[{"code":"too_small","minimum":1,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 1 character(s)","path":["skills",0]}]"#,
            ),
            (
                json!({ "schema": { "a": 1, "b": [null] } }),
                r#"ok	{"schema":{"a":1,"b":[null]}}"#,
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(outcome(&schema, &input), expected, "input {input}");
        }
    }

    #[test]
    fn an_agent_call_needs_a_prompt() {
        let schema = workflow_agent_call_input_schema();
        assert_eq!(
            outcome(&schema, &json!({ "prompt": "p", "opts": { "label": "l" } })),
            r#"ok	{"opts":{"label":"l"},"prompt":"p"}"#
        );
        assert_eq!(
            outcome(&schema, &json!({})),
            r#"err	[{"code":"invalid_type","expected":"string","received":"undefined","path":["prompt"],"message":"Required"}]"#
        );
    }

    #[test]
    fn run_stats_are_counters_and_strict() {
        let schema = script_workflow_run_stats_schema();
        let good = json!({
            "agentCalls": 1, "cachedAgentCalls": 0, "failedAgentCalls": 0,
            "tokens": { "cacheRead": 1, "cacheWrite": 2, "input": 3, "output": 4, "reasoning": 5, "total": 6 },
            "toolCalls": 7
        });
        assert_eq!(
            outcome(&schema, &good),
            r#"ok	{"agentCalls":1,"cachedAgentCalls":0,"failedAgentCalls":0,"tokens":{"cacheRead":1,"cacheWrite":2,"input":3,"output":4,"reasoning":5,"total":6},"toolCalls":7}"#
        );
        let bad = json!({
            "agentCalls": -1, "cachedAgentCalls": 0, "failedAgentCalls": 0,
            "tokens": { "cacheRead": 1, "cacheWrite": 2, "input": 3, "output": 4, "reasoning": 5, "total": 6, "x": 1 },
            "toolCalls": 1.5
        });
        assert_eq!(
            outcome(&schema, &bad),
            r#"err	[{"code":"too_small","minimum":0,"type":"number","inclusive":true,"exact":false,"message":"Number must be greater than or equal to 0","path":["agentCalls"]},{"code":"unrecognized_keys","keys":["x"],"path":["tokens"],"message":"Unrecognized key(s) in object: 'x'"},{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":["toolCalls"]}]"#
        );
    }

    #[test]
    fn the_status_arrays_match_the_enums() {
        let statuses = [
            ScriptWorkflowRunStatus::Pending,
            ScriptWorkflowRunStatus::Running,
            ScriptWorkflowRunStatus::Paused,
            ScriptWorkflowRunStatus::Completed,
            ScriptWorkflowRunStatus::Failed,
            ScriptWorkflowRunStatus::Cancelled,
        ];
        let names: Vec<&str> = statuses.iter().map(|status| status.as_str()).collect();
        assert_eq!(names, SCRIPT_WORKFLOW_RUN_STATUSES);
        let activity = [
            ScriptWorkflowActivityStatus::Queued,
            ScriptWorkflowActivityStatus::Running,
            ScriptWorkflowActivityStatus::Completed,
            ScriptWorkflowActivityStatus::Failed,
            ScriptWorkflowActivityStatus::Skipped,
            ScriptWorkflowActivityStatus::Cancelled,
            ScriptWorkflowActivityStatus::Cached,
            ScriptWorkflowActivityStatus::Lost,
        ];
        let names: Vec<&str> = activity.iter().map(|status| status.as_str()).collect();
        assert_eq!(names, SCRIPT_WORKFLOW_ACTIVITY_STATUSES);
        let scopes = [
            ScriptWorkflowDefinitionScope::Builtin,
            ScriptWorkflowDefinitionScope::Explicit,
            ScriptWorkflowDefinitionScope::Project,
            ScriptWorkflowDefinitionScope::User,
        ];
        let names: Vec<&str> = scopes.iter().map(|scope| scope.as_str()).collect();
        assert_eq!(names, SCRIPT_WORKFLOW_DEFINITION_SCOPES);
        for status in statuses {
            let wire = serde_json::to_value(status).expect("serializes");
            assert_eq!(wire, json!(status.as_str()));
        }
    }

    #[test]
    fn the_schemas_round_trip_through_their_types() {
        let meta: WorkflowScriptMeta = zc_schema::typed::from_value(
            zod3::parse(
                &workflow_script_meta_schema(),
                &json!({ "description": "d", "name": "n" }),
            )
            .expect("valid meta"),
        )
        .expect("deserializes");
        assert!(meta.phases.is_empty());
        assert_eq!(
            serde_json::to_string(&meta).expect("serializes"),
            r#"{"description":"d","name":"n","phases":[]}"#
        );

        let options = json!({
            "agentType": "explore", "isolation": "worktree", "maxTurns": 5, "schema": { "a": 1 },
            "skills": ["s"], "timeoutMs": 1000, "tools": ["Read"]
        });
        let parsed =
            zod3::parse(&workflow_agent_options_schema(), &options).expect("valid options");
        let typed: WorkflowAgentOptions = zc_schema::typed::from_value(parsed).expect("reads");
        assert_eq!(typed.isolation, Some(WorkflowAgentIsolation::Worktree));
        assert_eq!(serde_json::to_value(&typed).expect("writes"), options);

        let call = json!({ "callPath": "0.1", "opts": { "label": "l" }, "prompt": "p" });
        let parsed = zod3::parse(&workflow_agent_call_input_schema(), &call).expect("valid call");
        let typed: WorkflowAgentCallInput = zc_schema::typed::from_value(parsed).expect("reads");
        assert_eq!(serde_json::to_value(&typed).expect("writes"), call);
    }

    #[test]
    fn records_keep_absent_null_and_values_apart() {
        let run = json!({
            "args": null, "budgetSpent": 3, "createdAt": 1, "cwd": "/w", "id": "r", "kind": "script",
            "name": "n", "scriptHash": "h", "status": "running", "updatedAt": 2
        });
        let record: ScriptWorkflowRunRecord = serde_json::from_value(run.clone()).expect("reads");
        assert_eq!(record.args, Maybe::Null);
        assert_eq!(record.failure, Maybe::Absent);
        assert_eq!(
            serde_json::to_value(&record).expect("writes"),
            json!({
                "args": null, "budgetSpent": 3, "createdAt": 1, "cwd": "/w", "id": "r", "kind": "script",
                "name": "n", "scriptHash": "h", "status": "running", "updatedAt": 2
            })
        );

        let update: UpdateScriptWorkflowRunInput =
            serde_json::from_value(json!({ "id": "r", "completedAt": null, "currentPhase": "p" }))
                .expect("reads");
        assert_eq!(update.completed_at, Maybe::Null);
        assert_eq!(update.current_phase, Maybe::Value("p".to_string()));
        assert_eq!(update.started_at, Maybe::Absent);
        assert_eq!(
            serde_json::to_string(&update).expect("writes"),
            r#"{"completedAt":null,"currentPhase":"p","id":"r"}"#
        );

        let activity = json!({
            "attempt": 1, "callIndex": 0, "callPath": "0", "createdAt": 1, "id": "a", "inputHash": "h",
            "result": { "x": [1, null] }, "runId": "r", "status": "cached", "type": "agent", "updatedAt": 2
        });
        let record: ScriptWorkflowActivityRecord =
            serde_json::from_value(activity.clone()).expect("reads");
        assert_eq!(record.type_, ScriptWorkflowActivityType::Agent);
        assert_eq!(serde_json::to_value(&record).expect("writes"), activity);
    }

    #[test]
    fn the_run_record_rejects_another_kind() {
        let wrong = json!({
            "budgetSpent": 0, "createdAt": 1, "cwd": "/w", "id": "r", "kind": "graph", "name": "n",
            "scriptHash": "h", "status": "pending", "updatedAt": 2
        });
        assert!(serde_json::from_value::<ScriptWorkflowRunRecord>(wrong).is_err());
    }
}
