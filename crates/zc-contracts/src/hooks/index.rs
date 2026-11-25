//! Port of `apps/zcode-cli/packages/contracts/src/hooks/index.ts`: the hook vocabulary, hook
//! inputs and outputs, hook configuration and the lifecycle payload of hook runs.
//!
//! Differences from the TypeScript:
//! - Hook inputs are one enum tagged by `hookEventName`; the shared fields are a flattened
//!   `BaseHookInput`.
//! - `Partial<Record<HookEventName, HookMatcherConfig[]>>` is `HookEventMatchers`, a struct with
//!   one optional list per event in the order of `HooksRuntimeConfigPatchSchema.events` (the key
//!   order zod produces when it parses a configuration).
//! - Schema constants are functions; `DefaultHooksRuntimeConfig` is
//!   `default_hooks_runtime_config()`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, string, union,
    unknown,
};

use crate::interfaces::permission_port::PermissionUpdate;
use crate::interfaces::session_port::{CollaborationMode, RiskLevel};
use crate::interfaces::shared::{SessionId, TraceId, TurnId};
use crate::model::index::ModelToolSideEffectScope;

#[allow(unused_imports)] // empty until hooks/workspace_hook_trust.rs is ported (no lane yet)
pub use super::workspace_hook_trust::*;
#[allow(unused_imports)]
// empty until hooks/workspace_hook_trust_store.rs is ported (no lane yet)
pub use super::workspace_hook_trust_store::*;

/// The hook events (`HookEventName`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookEventName {
    /// A session starts.
    SessionStart,
    /// The user submits a prompt.
    UserPromptSubmit,
    /// Before a tool runs.
    PreToolUse,
    /// A permission is requested.
    PermissionRequest,
    /// After a tool succeeded.
    PostToolUse,
    /// After a tool failed.
    PostToolUseFailure,
    /// The agent stops.
    Stop,
}

impl HookEventName {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            HookEventName::SessionStart => "SessionStart",
            HookEventName::UserPromptSubmit => "UserPromptSubmit",
            HookEventName::PreToolUse => "PreToolUse",
            HookEventName::PermissionRequest => "PermissionRequest",
            HookEventName::PostToolUse => "PostToolUse",
            HookEventName::PostToolUseFailure => "PostToolUseFailure",
            HookEventName::Stop => "Stop",
        }
    }
}

/// How a hook run ended (`HookOutcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookOutcome {
    /// Success.
    #[serde(rename = "success")]
    Success,
    /// The hook blocked execution.
    #[serde(rename = "blocked")]
    Blocked,
    /// The hook failed.
    #[serde(rename = "failed")]
    Failed,
    /// The hook was cancelled.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// The hook timed out.
    #[serde(rename = "timed_out")]
    TimedOut,
}

/// Where a hook was configured (`HookSourceKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookSourceKind {
    /// User settings.
    #[serde(rename = "user")]
    User,
    /// A plugin.
    #[serde(rename = "plugin")]
    Plugin,
    /// Project settings.
    #[serde(rename = "project")]
    Project,
    /// Built in.
    #[serde(rename = "internal")]
    Internal,
}

/// The kind of a configuration source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookConfigSourceKind {
    /// User settings.
    #[serde(rename = "user")]
    User,
    /// Project settings.
    #[serde(rename = "project")]
    Project,
    /// Built in.
    #[serde(rename = "internal")]
    Internal,
}

/// Runtime-only provenance attached after user/plugin config validation (`HookConfigSource`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookConfigSource {
    /// The kind.
    pub kind: HookConfigSourceKind,
    /// The configuration file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// How a hook executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookExecutionType {
    /// A process with arguments.
    #[serde(rename = "process")]
    Process,
    /// A shell command.
    #[serde(rename = "command")]
    Command,
}

/// Whether a hook blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookExecutionMode {
    /// In the foreground.
    #[serde(rename = "foreground")]
    Foreground,
    /// In the background.
    #[serde(rename = "background")]
    Background,
}

/// Client-safe metadata of a hook execution; unredacted commands and execution I/O must never be
/// added here (`HookExecutionDescriptor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookExecutionDescriptor {
    /// Whether clients may show it.
    pub client_visible: bool,
    /// Where it was configured.
    pub source_kind: HookSourceKind,
    /// The configuration file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The plugin's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// How it executes.
    pub execution_type: HookExecutionType,
    /// Whether it blocks.
    pub execution_mode: HookExecutionMode,
    /// The redacted command.
    pub command_display: String,
    /// The timeout.
    pub timeout_ms: i64,
}

/// A hook's permission decision (`HookPermissionDecision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookPermissionDecision {
    /// Allow.
    #[serde(rename = "allow")]
    Allow,
    /// Ask the user.
    #[serde(rename = "ask")]
    Ask,
    /// Deny.
    #[serde(rename = "deny")]
    Deny,
}

/// The fields every hook input carries (`BaseHookInput`, without `hookEventName`, which is the
/// tag of [`HookInput`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseHookInput {
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// The working directory.
    pub cwd: String,
    /// The collaboration mode.
    pub mode: CollaborationMode,
    /// The session.
    pub session_id: SessionId,
    /// ISO time.
    pub timestamp: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
}

/// The error of a failed tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookToolError {
    /// The message.
    pub message: String,
    /// The error type.
    #[serde(rename = "type")]
    pub type_: String,
}

/// Why a session started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionStartSource {
    /// A fresh start.
    #[serde(rename = "startup")]
    Startup,
    /// A resume.
    #[serde(rename = "resume")]
    Resume,
    /// A clear.
    #[serde(rename = "clear")]
    Clear,
    /// A compaction.
    #[serde(rename = "compact")]
    Compact,
}

/// The input of a hook (`HookInput`), tagged by `hookEventName`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "hookEventName")]
pub enum HookInput {
    /// `PreToolUseHookInput`.
    #[serde(rename_all = "camelCase")]
    PreToolUse {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// The risk.
        risk_level: RiskLevel,
        /// What the tool may touch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side_effect_scope: Option<ModelToolSideEffectScope>,
        /// The tool call.
        tool_call_id: String,
        /// The tool input.
        tool_input: Value,
        /// The tool.
        tool_name: String,
    },
    /// `PermissionRequestHookInput`.
    #[serde(rename_all = "camelCase")]
    PermissionRequest {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// Suggested rules.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission_suggestions: Option<Vec<PermissionUpdate>>,
        /// Why the tool asks.
        reason: String,
        /// The request.
        request_id: String,
        /// The risk.
        risk_level: RiskLevel,
        /// What the tool may touch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side_effect_scope: Option<ModelToolSideEffectScope>,
        /// The tool call.
        tool_call_id: String,
        /// The tool input.
        tool_input: Value,
        /// The tool.
        tool_name: String,
    },
    /// `PostToolUseHookInput`.
    #[serde(rename_all = "camelCase")]
    PostToolUse {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// Artifact references.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artifact_refs: Option<Vec<String>>,
        /// The tool call.
        tool_call_id: String,
        /// The tool input.
        tool_input: Value,
        /// The tool.
        tool_name: String,
        /// The tool's response.
        tool_response: Value,
        /// A preview of the result.
        tool_result_preview: String,
    },
    /// `PostToolUseFailureHookInput`.
    #[serde(rename_all = "camelCase")]
    PostToolUseFailure {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// The error.
        error: HookToolError,
        /// Whether the failure was an interrupt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_interrupt: Option<bool>,
        /// The tool call.
        tool_call_id: String,
        /// The tool input.
        tool_input: Value,
        /// The tool.
        tool_name: String,
    },
    /// `UserPromptSubmitHookInput`.
    #[serde(rename_all = "camelCase")]
    UserPromptSubmit {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// A summary of the attachments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attachments_summary: Option<String>,
        /// The prompt.
        prompt: String,
    },
    /// `SessionStartHookInput`.
    #[serde(rename_all = "camelCase")]
    SessionStart {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// The model.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Why the session started.
        source: SessionStartSource,
    },
    /// `StopHookInput`.
    #[serde(rename_all = "camelCase")]
    Stop {
        /// The shared fields.
        #[serde(flatten)]
        base: BaseHookInput,
        /// A preview of the response.
        response_preview: String,
        /// The response text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        response_text: Option<String>,
        /// Whether a stop hook is already active.
        stop_hook_active: bool,
        /// Tool calls of the turn.
        tool_call_count: i64,
    },
}

impl HookInput {
    /// The event of the input.
    pub fn hook_event_name(&self) -> HookEventName {
        match self {
            HookInput::PreToolUse { .. } => HookEventName::PreToolUse,
            HookInput::PermissionRequest { .. } => HookEventName::PermissionRequest,
            HookInput::PostToolUse { .. } => HookEventName::PostToolUse,
            HookInput::PostToolUseFailure { .. } => HookEventName::PostToolUseFailure,
            HookInput::UserPromptSubmit { .. } => HookEventName::UserPromptSubmit,
            HookInput::SessionStart { .. } => HookEventName::SessionStart,
            HookInput::Stop { .. } => HookEventName::Stop,
        }
    }

    /// The shared fields.
    pub fn base(&self) -> &BaseHookInput {
        match self {
            HookInput::PreToolUse { base, .. }
            | HookInput::PermissionRequest { base, .. }
            | HookInput::PostToolUse { base, .. }
            | HookInput::PostToolUseFailure { base, .. }
            | HookInput::UserPromptSubmit { base, .. }
            | HookInput::SessionStart { base, .. }
            | HookInput::Stop { base, .. } => base,
        }
    }
}

/// A PermissionRequest hook's decision (`PermissionRequestHookDecision`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "behavior")]
pub enum PermissionRequestHookDecision {
    /// Allow.
    #[serde(rename = "allow", rename_all = "camelCase")]
    Allow {
        /// Rules to persist.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission_updates: Option<Vec<PermissionUpdate>>,
        /// Rules to persist (alternative name).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_permissions: Option<Vec<PermissionUpdate>>,
        /// A replacement input.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_input: Option<Value>,
    },
    /// Deny.
    #[serde(rename = "deny")]
    Deny {
        /// Whether to interrupt the turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interrupt: Option<bool>,
        /// The message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

/// Event-specific hook output (`HookSpecificOutput`), tagged by `hookEventName`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "hookEventName")]
pub enum HookSpecificOutput {
    /// For PreToolUse.
    #[serde(rename_all = "camelCase")]
    PreToolUse {
        /// Extra model context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        additional_context: Option<String>,
        /// The permission decision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission_decision: Option<HookPermissionDecision>,
        /// Why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission_decision_reason: Option<String>,
        /// A replacement input.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_input: Option<Value>,
    },
    /// For UserPromptSubmit.
    #[serde(rename_all = "camelCase")]
    UserPromptSubmit {
        /// Extra model context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        additional_context: Option<String>,
    },
    /// For SessionStart.
    #[serde(rename_all = "camelCase")]
    SessionStart {
        /// Extra model context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        additional_context: Option<String>,
    },
    /// For PostToolUse.
    #[serde(rename_all = "camelCase")]
    PostToolUse {
        /// Extra model context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        additional_context: Option<String>,
    },
    /// For PostToolUseFailure.
    #[serde(rename_all = "camelCase")]
    PostToolUseFailure {
        /// Extra model context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        additional_context: Option<String>,
    },
    /// For PermissionRequest.
    PermissionRequest {
        /// The decision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<PermissionRequestHookDecision>,
    },
    /// For Stop.
    #[serde(rename_all = "camelCase")]
    Stop {
        /// Extra model context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        additional_context: Option<String>,
    },
}

/// A hook's top-level decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookDecision {
    /// Approve.
    #[serde(rename = "approve")]
    Approve,
    /// Block.
    #[serde(rename = "block")]
    Block,
}

/// The JSON a hook prints (`HookJSONOutput`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookJsonOutput {
    /// Extra model context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
    /// Extra model context (snake_case spelling).
    #[serde(
        rename = "additional_context",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub additional_context_snake: Option<String>,
    /// Whether to continue.
    #[serde(rename = "continue", default, skip_serializing_if = "Option::is_none")]
    pub continue_: Option<bool>,
    /// The decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<HookDecision>,
    /// Event-specific output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<HookSpecificOutput>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The stop reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// Whether to hide the output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppress_output: Option<bool>,
    /// A system message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_message: Option<String>,
}

fn permission_update_schema() -> Schema {
    object([
        ("type", literal("addRules")),
        ("behavior", enum_(&["allow", "deny", "ask"])),
        (
            "rules",
            array(object([
                ("toolName", string().min(1)),
                ("ruleContent", string().optional()),
            ])),
        ),
    ])
}

fn permission_request_hook_decision_schema() -> Schema {
    union(vec![
        object([
            ("behavior", literal("allow")),
            (
                "permissionUpdates",
                array(permission_update_schema()).optional(),
            ),
            (
                "updatedPermissions",
                array(permission_update_schema()).optional(),
            ),
            ("updatedInput", unknown().optional()),
        ]),
        object([
            ("behavior", literal("deny")),
            ("interrupt", boolean().optional()),
            ("message", string().optional()),
        ]),
    ])
}

/// `HookSpecificOutputSchema`.
pub fn hook_specific_output_schema() -> Schema {
    let context_only = |event: HookEventName| {
        object([
            ("additionalContext", string().optional()),
            ("hookEventName", literal(event.as_str())),
        ])
    };
    discriminated_union(
        "hookEventName",
        vec![
            object([
                ("additionalContext", string().optional()),
                ("hookEventName", literal(HookEventName::PreToolUse.as_str())),
                (
                    "permissionDecision",
                    enum_(&["allow", "ask", "deny"]).optional(),
                ),
                ("permissionDecisionReason", string().optional()),
                ("updatedInput", unknown().optional()),
            ]),
            context_only(HookEventName::UserPromptSubmit),
            context_only(HookEventName::SessionStart),
            context_only(HookEventName::PostToolUse),
            context_only(HookEventName::PostToolUseFailure),
            object([
                (
                    "decision",
                    permission_request_hook_decision_schema().optional(),
                ),
                (
                    "hookEventName",
                    literal(HookEventName::PermissionRequest.as_str()),
                ),
            ]),
            context_only(HookEventName::Stop),
        ],
    )
}

/// `HookJSONOutputSchema`.
pub fn hook_json_output_schema() -> Schema {
    object([
        ("additionalContext", string().optional()),
        ("additional_context", string().optional()),
        ("continue", boolean().optional()),
        ("decision", enum_(&["approve", "block"]).optional()),
        (
            "hookSpecificOutput",
            hook_specific_output_schema().optional(),
        ),
        ("reason", string().optional()),
        ("stopReason", string().optional()),
        ("suppressOutput", boolean().optional()),
        ("systemMessage", string().optional()),
    ])
}

/// The plugin a hook belongs to (`HookPluginContext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookPluginContext {
    /// The plugin's data directory.
    pub data_path: String,
    /// The plugin.
    pub id: String,
    /// The plugin's name.
    pub name: String,
    /// The plugin's root directory.
    pub root_path: String,
    /// The actual hooks.json or manifest source; other plugin consumers may omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
}

/// `shell` of a command hook: `true` (the default shell) or a shell path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookShell {
    /// `true`.
    Default,
    /// A shell.
    Path(String),
}

impl Serialize for HookShell {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            HookShell::Default => serializer.serialize_bool(true),
            HookShell::Path(path) => serializer.serialize_str(path),
        }
    }
}

impl<'de> Deserialize<'de> for HookShell {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Bool(true) => Ok(HookShell::Default),
            Value::String(path) => Ok(HookShell::Path(path)),
            other => Err(serde::de::Error::custom(format!(
                "expected true or a shell path, got {other}"
            ))),
        }
    }
}

/// A shell command hook (`HookCommandConfig`; `type` is `"command"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookCommandConfig {
    /// Run without waiting.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The command.
    pub command: String,
    /// Whether it is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<HookPluginContext>,
    /// The shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<HookShell>,
    /// Runtime-only provenance; the public config schema deliberately strips this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HookConfigSource>,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The timeout in seconds.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub timeout: Option<f64>,
    /// The timeout in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

/// A process hook (`HookProcessConfig`; `type` is `"process"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookProcessConfig {
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// The program.
    pub command: String,
    /// Whether it is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<HookPluginContext>,
    /// Runtime-only provenance; the public config schema deliberately strips this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HookConfigSource>,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The timeout in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

/// A hook (`HookConfig`), tagged by `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HookConfig {
    /// A shell command.
    #[serde(rename = "command")]
    Command(HookCommandConfig),
    /// A process.
    #[serde(rename = "process")]
    Process(HookProcessConfig),
}

/// The hooks of one matcher (`HookMatcherConfig`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookMatcherConfig {
    /// The hooks.
    pub hooks: Vec<HookConfig>,
    /// The tool matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
}

/// Matchers per event (`Partial<Record<HookEventName, HookMatcherConfig[]>>`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HookEventMatchers {
    /// SessionStart.
    #[serde(
        rename = "SessionStart",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub session_start: Option<Vec<HookMatcherConfig>>,
    /// UserPromptSubmit.
    #[serde(
        rename = "UserPromptSubmit",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub user_prompt_submit: Option<Vec<HookMatcherConfig>>,
    /// PreToolUse.
    #[serde(
        rename = "PreToolUse",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub pre_tool_use: Option<Vec<HookMatcherConfig>>,
    /// PermissionRequest.
    #[serde(
        rename = "PermissionRequest",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub permission_request: Option<Vec<HookMatcherConfig>>,
    /// PostToolUse.
    #[serde(
        rename = "PostToolUse",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub post_tool_use: Option<Vec<HookMatcherConfig>>,
    /// PostToolUseFailure.
    #[serde(
        rename = "PostToolUseFailure",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub post_tool_use_failure: Option<Vec<HookMatcherConfig>>,
    /// Stop.
    #[serde(rename = "Stop", default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<Vec<HookMatcherConfig>>,
}

impl HookEventMatchers {
    /// The matchers of one event.
    pub fn get(&self, event: HookEventName) -> Option<&[HookMatcherConfig]> {
        match event {
            HookEventName::SessionStart => self.session_start.as_deref(),
            HookEventName::UserPromptSubmit => self.user_prompt_submit.as_deref(),
            HookEventName::PreToolUse => self.pre_tool_use.as_deref(),
            HookEventName::PermissionRequest => self.permission_request.as_deref(),
            HookEventName::PostToolUse => self.post_tool_use.as_deref(),
            HookEventName::PostToolUseFailure => self.post_tool_use_failure.as_deref(),
            HookEventName::Stop => self.stop.as_deref(),
        }
    }

    /// The matcher list slot of one event.
    pub fn slot_mut(&mut self, event: HookEventName) -> &mut Option<Vec<HookMatcherConfig>> {
        match event {
            HookEventName::SessionStart => &mut self.session_start,
            HookEventName::UserPromptSubmit => &mut self.user_prompt_submit,
            HookEventName::PreToolUse => &mut self.pre_tool_use,
            HookEventName::PermissionRequest => &mut self.permission_request,
            HookEventName::PostToolUse => &mut self.post_tool_use,
            HookEventName::PostToolUseFailure => &mut self.post_tool_use_failure,
            HookEventName::Stop => &mut self.stop,
        }
    }
}

/// The effective hook configuration (`HooksRuntimeConfig`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HooksRuntimeConfig {
    /// Whether hooks run.
    pub enabled: bool,
    /// Matchers per event.
    pub events: HookEventMatchers,
    /// The output byte limit.
    pub max_output_bytes: i64,
    /// The default timeout.
    pub timeout_ms: i64,
}

/// A change to the hook configuration (`HooksRuntimeConfigPatch`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HooksRuntimeConfigPatch {
    /// Whether hooks run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Matchers per event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<HookEventMatchers>,
    /// The output byte limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_bytes: Option<i64>,
    /// The default timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

/// The lifecycle payload of a hook run event (`HookRunLifecyclePayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookRunLifecyclePayload {
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// New events always carry this; optional so old persisted events stay replayable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descriptor: Option<HookExecutionDescriptor>,
    /// Sanitized human-readable reason when the hook itself blocked execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_reason: Option<String>,
    /// The duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// The error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// The event.
    pub hook_event_name: HookEventName,
    /// The hook's index.
    pub hook_index: i64,
    /// The number of hooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_count: Option<i64>,
    /// The invocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_invocation_id: Option<String>,
    /// The run.
    pub hook_run_id: String,
    /// The hook's source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_source: Option<String>,
    /// The matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// The outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<HookOutcome>,
    /// Output bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<i64>,
    /// The permission request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// When the run started (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// A stderr preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_preview: Option<String>,
    /// A stdout preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_preview: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Whether output was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `HookProcessConfigSchema`.
pub fn hook_process_config_schema() -> Schema {
    object([
        ("type", literal("process")),
        ("command", string().min(1)),
        ("enabled", boolean().optional()),
        ("args", array(string()).optional()),
        ("timeoutMs", number().int().positive().optional()),
        ("statusMessage", string().optional()),
    ])
}

/// `HookCommandConfigSchema`.
pub fn hook_command_config_schema() -> Schema {
    object([
        ("type", literal("command")),
        ("command", string().min(1)),
        ("enabled", boolean().optional()),
        ("async", boolean().optional()),
        (
            "shell",
            union(vec![literal(true), string().min(1)]).optional(),
        ),
        ("timeout", number().positive().optional()),
        ("timeoutMs", number().int().positive().optional()),
        ("statusMessage", string().optional()),
    ])
}

/// `HookConfigSchema`.
pub fn hook_config_schema() -> Schema {
    discriminated_union(
        "type",
        vec![hook_process_config_schema(), hook_command_config_schema()],
    )
}

/// `HookMatcherConfigSchema`.
pub fn hook_matcher_config_schema() -> Schema {
    object([
        ("matcher", string().optional()),
        ("hooks", array(hook_config_schema()).min(1)),
    ])
}

/// `HooksRuntimeConfigPatchSchema`.
pub fn hooks_runtime_config_patch_schema() -> Schema {
    let matchers = || array(hook_matcher_config_schema()).optional();
    object([
        ("enabled", boolean().optional()),
        ("timeoutMs", number().int().positive().optional()),
        ("maxOutputBytes", number().int().positive().optional()),
        (
            "events",
            object([
                ("SessionStart", matchers()),
                ("UserPromptSubmit", matchers()),
                ("PreToolUse", matchers()),
                ("PermissionRequest", matchers()),
                ("PostToolUse", matchers()),
                ("PostToolUseFailure", matchers()),
                ("Stop", matchers()),
            ])
            .strict()
            .optional(),
        ),
    ])
}

/// The default hook configuration (`DefaultHooksRuntimeConfig`): disabled, no events, 32 KiB of
/// output, 60 s timeout.
pub fn default_hooks_runtime_config() -> HooksRuntimeConfig {
    HooksRuntimeConfig {
        enabled: false,
        events: HookEventMatchers::default(),
        max_output_bytes: 32768,
        timeout_ms: 60000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hook_input_is_tagged_by_event_name() {
        let value = json!({
            "hookEventName": "PreToolUse",
            "cwd": "/w",
            "mode": "build",
            "sessionId": "sess_1",
            "timestamp": "2026-01-01T00:00:00.000Z",
            "traceId": "t",
            "riskLevel": "high",
            "toolCallId": "tool_1",
            "toolInput": {"command": "ls"},
            "toolName": "Bash"
        });
        let input: HookInput = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(input.hook_event_name(), HookEventName::PreToolUse);
        assert_eq!(input.base().cwd, "/w");
        assert_eq!(serde_json::to_value(&input).unwrap(), value);
    }

    #[test]
    fn hook_output_schema_strips_unknown_keys_and_checks_decisions() {
        let schema = hook_json_output_schema();
        let parsed = zc_schema::zod3::parse(
            &schema,
            &json!({
                "continue": false,
                "extra": 1,
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": {"behavior": "deny", "message": "no"}
                }
            }),
        )
        .unwrap();
        assert_eq!(
            parsed,
            json!({
                "continue": false,
                "hookSpecificOutput": {
                    "decision": {"behavior": "deny", "message": "no"},
                    "hookEventName": "PermissionRequest"
                }
            })
        );
        let output: HookJsonOutput = serde_json::from_value(parsed).unwrap();
        assert_eq!(output.continue_, Some(false));
        assert!(
            zc_schema::zod3::parse(
                &schema,
                &json!({"hookSpecificOutput": {"hookEventName": "Nope"}})
            )
            .is_err()
        );
    }

    #[test]
    fn config_patch_parses_and_types() {
        let value = json!({
            "enabled": true,
            "events": {
                "PreToolUse": [{
                    "matcher": "Bash",
                    "hooks": [
                        {"type": "command", "command": "check.sh", "shell": true, "timeout": 1.5},
                        {"type": "process", "command": "node", "args": ["x.js"]}
                    ]
                }]
            }
        });
        let parsed = zc_schema::zod3::parse(&hooks_runtime_config_patch_schema(), &value).unwrap();
        let patch: HooksRuntimeConfigPatch = serde_json::from_value(parsed).unwrap();
        let matchers = patch
            .events
            .as_ref()
            .unwrap()
            .get(HookEventName::PreToolUse)
            .unwrap();
        assert_eq!(matchers[0].hooks.len(), 2);
        assert!(matches!(
            &matchers[0].hooks[0],
            HookConfig::Command(HookCommandConfig { shell: Some(HookShell::Default), timeout: Some(t), .. }) if *t == 1.5
        ));
        assert!(
            zc_schema::zod3::parse(
                &hooks_runtime_config_patch_schema(),
                &json!({"events": {"Unknown": []}})
            )
            .is_err()
        );
        assert_eq!(default_hooks_runtime_config().timeout_ms, 60000);
    }
}
