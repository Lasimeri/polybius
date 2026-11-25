//! Port of `apps/zcode-cli/packages/contracts/src/tools/contract.ts`: the shared tool declaration
//! surface (side-effect scopes, permission, result budget, timeout, cancellation and trace
//! policies) and the two capability predicates the executor and the workflow driver share.
//!
//! Differences from the TypeScript: the two `ReadonlySet` constants are slices (membership is all
//! that is read); the capability object literals of the predicates are `ToolCallCapability`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::interfaces::session_port::RiskLevel;

/// What a tool call may touch (`ToolSideEffectScope`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolSideEffectScope {
    /// No side effect.
    #[serde(rename = "none")]
    None,
    /// The workspace file system.
    #[serde(rename = "workspace")]
    Workspace,
    /// The git repository.
    #[serde(rename = "git")]
    Git,
    /// The network.
    #[serde(rename = "network")]
    Network,
    /// The host system (shell, processes).
    #[serde(rename = "system")]
    System,
    /// The session itself (results and questions handed back to the caller).
    #[serde(rename = "session")]
    Session,
    /// Asking the user.
    #[serde(rename = "userInteraction")]
    UserInteraction,
}

impl ToolSideEffectScope {
    /// The wire string of the scope.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolSideEffectScope::None => "none",
            ToolSideEffectScope::Workspace => "workspace",
            ToolSideEffectScope::Git => "git",
            ToolSideEffectScope::Network => "network",
            ToolSideEffectScope::System => "system",
            ToolSideEffectScope::Session => "session",
            ToolSideEffectScope::UserInteraction => "userInteraction",
        }
    }
}

/// The side-effect scopes that rewrite the workspace: the file system, git, and shell / host
/// execution that cannot be proven read-only. `network`, `session`, `userInteraction` and `none`
/// do not touch the workspace. The dynamic-workflow import cache uses this to detect "the first
/// write": a call whose resolved capability has `readOnly !== true` and whose scope is in this set
/// is a write. It lives in contracts because the executor that sets the mark (core) and the driver
/// that consumes it (bootstrap) must apply the same rule.
pub const WORKSPACE_MUTATING_SIDE_EFFECT_SCOPES: &[ToolSideEffectScope] = &[
    ToolSideEffectScope::Workspace,
    ToolSideEffectScope::Git,
    ToolSideEffectScope::System,
];

/// The resolved capability of one tool call, as the two predicates below read it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolCallCapability {
    /// `readOnly`.
    pub read_only: Option<bool>,
    /// `sideEffectScope`.
    pub side_effect_scope: Option<ToolSideEffectScope>,
}

/// Whether one tool call (by its resolved capability) rewrites the workspace. A missing scope
/// counts as rewriting (conservative: what is not declared is not trusted).
pub fn is_workspace_mutating_tool_call(capability: ToolCallCapability) -> bool {
    if capability.read_only == Some(true) {
        return false;
    }
    match capability.side_effect_scope {
        None => true,
        Some(scope) => WORKSPACE_MUTATING_SIDE_EFFECT_SCOPES.contains(&scope),
    }
}

/// Side-effect scopes that serve only the protocol itself and neither look at nor change the
/// outside world: `session` hands a result or a question back to the caller (dynamic-workflow
/// `submit_result` and `escalate` are here), `userInteraction` asks the user.
const PROTOCOL_ONLY_SIDE_EFFECT_SCOPES: &[ToolSideEffectScope] = &[
    ToolSideEffectScope::Session,
    ToolSideEffectScope::UserInteraction,
];

/// Whether one tool call **looks at or changes the outside world** (reads files, runs commands,
/// uses the network, ...).
///
/// Division of labour with `is_workspace_mutating_tool_call`: that one decides "writes" and
/// closes the amend-resume import cache; this one decides "touches" and tells whether a cache
/// entry is **pure** (answered only from instructions and the transcript prefix, so it may still
/// hit after the gate closes). Reading counts as touching: `Read` declares scope `none` (it has
/// no side effect) but its answer depends on the workspace. So the test is by exclusion: only the
/// protocol scopes (`session` / `userInteraction`) are excluded, everything else touches, and a
/// missing scope touches too.
pub fn is_world_touching_tool_call(capability: ToolCallCapability) -> bool {
    match capability.side_effect_scope {
        None => true,
        Some(scope) => !PROTOCOL_ONLY_SIDE_EFFECT_SCOPES.contains(&scope),
    }
}

/// Which part of a call a permission pattern is matched against (`ToolPermissionPatternSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolPermissionPatternSource {
    /// No pattern.
    #[serde(rename = "none")]
    None,
    /// The tool name.
    #[serde(rename = "toolName")]
    ToolName,
    /// The whole input.
    #[serde(rename = "input")]
    Input,
    /// A path in the input.
    #[serde(rename = "path")]
    Path,
    /// A shell command in the input.
    #[serde(rename = "command")]
    Command,
    /// A network target in the input.
    #[serde(rename = "network")]
    Network,
    /// A tool-specific extractor.
    #[serde(rename = "custom")]
    Custom,
}

/// How an oversized result is handled (`ToolResultBudgetStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolResultBudgetStrategy {
    /// Keep it inline.
    #[serde(rename = "inline")]
    Inline,
    /// Truncate it.
    #[serde(rename = "truncate")]
    Truncate,
    /// Persist it as an artifact and send a preview.
    #[serde(rename = "artifact")]
    Artifact,
}

/// Where a tool runs (`ToolExecutionMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolExecutionMode {
    /// Executed by this client.
    #[serde(rename = "client")]
    Client,
    /// Executed by the provider (a provider-native tool).
    #[serde(rename = "providerNative")]
    ProviderNative,
}

/// The `fallback` of a provider-native tool: only `"disabled"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderNativeToolFallback {
    /// `"disabled"`.
    #[serde(rename = "disabled")]
    Disabled,
}

/// The `kind` of a provider-native tool spec: only `"provider_native"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderNativeToolKind {
    /// `"provider_native"`.
    #[serde(rename = "provider_native")]
    ProviderNative,
}

/// A tool the provider executes itself (`ProviderNativeToolSpec`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderNativeToolSpec {
    /// Always `provider_native`.
    pub kind: ProviderNativeToolKind,
    /// The tool's name in this program.
    pub logical_name: String,
    /// The tool's name at the provider.
    pub provider_tool_name: String,
    /// Providers that support it; absent means all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_ids: Option<Vec<String>>,
    /// Fixed arguments sent with the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// Always `disabled`.
    pub fallback: ProviderNativeToolFallback,
}

/// Which rule wins when deny and ask both apply (`denyPriority`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolDenyPriority {
    /// Deny rules are checked before asking.
    #[serde(rename = "beforeAsk")]
    BeforeAsk,
    /// Deny rules are checked after static allow rules.
    #[serde(rename = "afterStaticAllow")]
    AfterStaticAllow,
}

/// `askOptions.allowAlways`: `false` or `"session"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolAskAllowAlways {
    /// `false`: no persistent "always allow" option.
    No,
    /// `"session"`: "always allow" lives in the session's memory only.
    Session,
}

impl Serialize for ToolAskAllowAlways {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ToolAskAllowAlways::No => serializer.serialize_bool(false),
            ToolAskAllowAlways::Session => serializer.serialize_str("session"),
        }
    }
}

impl<'de> Deserialize<'de> for ToolAskAllowAlways {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Bool(false) => Ok(ToolAskAllowAlways::No),
            Value::String(text) if text == "session" => Ok(ToolAskAllowAlways::Session),
            other => Err(serde::de::Error::custom(format!(
                "expected false or \"session\", got {other}"
            ))),
        }
    }
}

/// `askOptions` of a permission spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAskOptions {
    /// Narrows the "always allow" option.
    pub allow_always: ToolAskAllowAlways,
}

/// The literal `true` (for fields typed `true` in TS, such as `alwaysAsk?: true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct True;

impl Serialize for True {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(True)
        } else {
            Err(serde::de::Error::custom("expected true"))
        }
    }
}

/// How a tool is gated by permissions (`ToolPermissionSpec`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPermissionSpec {
    /// The permission name.
    pub permission: String,
    /// Why the permission is needed.
    pub reason: String,
    /// The risk of the tool.
    pub risk_level: RiskLevel,
    /// What the tool may touch.
    pub side_effect_scope: ToolSideEffectScope,
    /// Whether the tool asks by default.
    pub needs_approval: bool,
    /// What the permission patterns match against.
    pub pattern_sources: Vec<ToolPermissionPatternSource>,
    /// What "always allow" patterns match against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_allow_pattern_sources: Option<Vec<ToolPermissionPatternSource>>,
    /// Which rule wins when deny and ask both apply.
    pub deny_priority: ToolDenyPriority,
    /// Requires explicit user approval in every permission mode. Unlike `needs_approval`, which
    /// the permissive modes may short-circuit, this survives yolo's pass-through and plan mode's
    /// read-only pass-through: the tool's unit of work is large enough that no permissiveness
    /// setting should run it unattended.
    ///
    /// It overrides allow-granting branches only, never deny-granting ones: an explicitly
    /// disallowed tool stays denied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_ask: Option<True>,
    /// Narrows the options offered when this tool asks. `allowAlways: false` suppresses the
    /// persistent project rule: a tool whose input is different code on every call cannot have a
    /// decision remembered without permanently disabling its gate. `"session"` swaps the
    /// persistent rule for an in-memory, session-scoped one ("Always allow in this session"):
    /// the gate stays closed for the rest of this runtime only, and every new session (restart,
    /// cold resume, `/new`) asks again first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_options: Option<ToolAskOptions>,
}

/// `preview.direction` of a result budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolResultPreviewDirection {
    /// Keep the beginning.
    #[serde(rename = "head")]
    Head,
    /// Keep the end.
    #[serde(rename = "tail")]
    Tail,
}

/// `preview` of a result budget.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultBudgetPreview {
    /// Preview byte limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    /// Preview line limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<i64>,
    /// Which end the preview keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<ToolResultPreviewDirection>,
}

/// `artifact.retention` of a result budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolResultArtifactRetention {
    /// Kept for the session.
    #[serde(rename = "session")]
    Session,
    /// Kept for the project.
    #[serde(rename = "project")]
    Project,
    /// Temporary.
    #[serde(rename = "temporary")]
    Temporary,
}

/// `artifact` of a result budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultBudgetArtifact {
    /// Whether artifact persistence is enabled.
    pub enabled: bool,
    /// How long the artifact is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<ToolResultArtifactRetention>,
}

/// How large a tool result may get before it is summarized, truncated or redirected
/// (`ToolResultBudget`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultBudget {
    /// Inline UI/event threshold before a result should be summarized, truncated, or redirected.
    pub max_inline_bytes: i64,
    /// Provider-visible inline threshold. For the artifact strategy this is the threshold that
    /// triggers artifact persistence; the successful `<persisted-output>` preview uses its own
    /// preview budget.
    pub max_model_bytes: i64,
    /// What happens above the thresholds.
    pub strategy: ToolResultBudgetStrategy,
    /// Preview limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<ToolResultBudgetPreview>,
    /// Artifact persistence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ToolResultBudgetArtifact>,
}

/// A tool without a timeout (`NoToolTimeoutPolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoToolTimeoutPolicy {}

/// A tool with a timeout (`TimedToolTimeoutPolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimedToolTimeoutPolicy {
    /// The default timeout.
    pub default_ms: i64,
    /// The largest timeout a call may ask for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_ms: Option<i64>,
    /// Whether a call may override the default.
    pub allow_call_override: bool,
    /// Extra wall-clock budget reserved for cancellation and adapter cleanup after the tool's
    /// own timeout. The user-facing timeout still comes from `default_ms` or the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleanup_grace_ms: Option<i64>,
}

/// The timeout policy of a tool (`ToolTimeoutPolicy`): `{kind: "none"}` or a timed policy whose
/// `kind` is `"timed"` or absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTimeoutPolicy {
    /// `{kind: "none"}`.
    None(NoToolTimeoutPolicy),
    /// A timed policy; `explicit_kind` records whether `kind: "timed"` was written.
    Timed {
        /// Whether the object carried `kind: "timed"`.
        explicit_kind: bool,
        /// The policy.
        policy: TimedToolTimeoutPolicy,
    },
}

impl Serialize for ToolTimeoutPolicy {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = Map::new();
        match self {
            ToolTimeoutPolicy::None(_) => {
                map.insert("kind".to_string(), Value::from("none"));
            }
            ToolTimeoutPolicy::Timed {
                explicit_kind,
                policy,
            } => {
                if *explicit_kind {
                    map.insert("kind".to_string(), Value::from("timed"));
                }
                if let Value::Object(fields) =
                    serde_json::to_value(policy).map_err(serde::ser::Error::custom)?
                {
                    map.extend(fields);
                }
            }
        }
        map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ToolTimeoutPolicy {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut map = Map::<String, Value>::deserialize(deserializer)?;
        match map.remove("kind") {
            Some(Value::String(kind)) if kind == "none" => {
                Ok(ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}))
            }
            Some(Value::String(kind)) if kind == "timed" => Ok(ToolTimeoutPolicy::Timed {
                explicit_kind: true,
                policy: serde_json::from_value(Value::Object(map))
                    .map_err(serde::de::Error::custom)?,
            }),
            None => Ok(ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: serde_json::from_value(Value::Object(map))
                    .map_err(serde::de::Error::custom)?,
            }),
            Some(other) => Err(serde::de::Error::custom(format!(
                "unknown timeout policy kind {other}"
            ))),
        }
    }
}

/// `cleanup` of a cancellation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCancellationCleanup {
    /// No cleanup.
    #[serde(rename = "none")]
    None,
    /// Cleanup is attempted.
    #[serde(rename = "bestEffort")]
    BestEffort,
    /// Cleanup must finish.
    #[serde(rename = "required")]
    Required,
}

/// How a tool reacts to cancellation (`ToolCancellationPolicy`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCancellationPolicy {
    /// Whether cancellation is supported.
    pub supported: bool,
    /// The cleanup obligation.
    pub cleanup: ToolCancellationCleanup,
    /// The message shown to the user on cancellation.
    pub user_visible_message: String,
}

/// How much of a tool's input or output is recorded in traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolTraceRecording {
    /// A summary.
    #[serde(rename = "summary")]
    Summary,
    /// Everything.
    #[serde(rename = "full")]
    Full,
    /// Nothing.
    #[serde(rename = "none")]
    None,
}

/// How a tool is traced (`ToolTracePolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolTracePolicy {
    /// Always `true`.
    pub required: True,
    /// Whether the trace context is passed to adapters.
    pub propagate_to_adapters: bool,
    /// How much input is recorded.
    pub record_input: ToolTraceRecording,
    /// How much output is recorded.
    pub record_output: ToolTraceRecording,
}

/// The full declaration of a tool (`ToolContractDeclaration`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolContractDeclaration {
    /// The capability name.
    pub capability: String,
    /// Where the tool runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_mode: Option<ToolExecutionMode>,
    /// The provider-native spec, for provider-executed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_native: Option<ProviderNativeToolSpec>,
    /// The input JSON Schema.
    pub input_schema: Map<String, Value>,
    /// The output JSON Schema.
    pub output_schema: Map<String, Value>,
    /// Declares that `input_schema` **qualifies** for the provider's strict mode (Anthropic
    /// `strict: true`: constrained decoding guarantees that `tool_use.input` satisfies the
    /// schema exactly). A qualification, not an order: the adapter decides per provider and model
    /// whether to send it, and folds keywords the strict subset cannot express into the
    /// description. Absent means not strict. The first user is the typed `submit_result` of dwf
    /// mono subagents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    /// Whether the tool needs the user to interact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_user_interaction: Option<bool>,
    /// The permission gate.
    pub permission: ToolPermissionSpec,
    /// The result budget.
    pub result_budget: ToolResultBudget,
    /// The timeout policy.
    pub timeout: ToolTimeoutPolicy,
    /// The cancellation policy.
    pub cancellation: ToolCancellationPolicy,
    /// The trace policy.
    pub trace: ToolTracePolicy,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workspace_mutation_follows_read_only_and_scope() {
        let cases = [
            (Some(true), Some(ToolSideEffectScope::Workspace), false),
            (Some(false), Some(ToolSideEffectScope::Workspace), true),
            (None, Some(ToolSideEffectScope::Git), true),
            (None, Some(ToolSideEffectScope::System), true),
            (None, Some(ToolSideEffectScope::Network), false),
            (None, Some(ToolSideEffectScope::None), false),
            (None, Some(ToolSideEffectScope::Session), false),
            (None, None, true),
            (Some(true), None, false),
        ];
        for (read_only, side_effect_scope, expected) in cases {
            let capability = ToolCallCapability {
                read_only,
                side_effect_scope,
            };
            assert_eq!(
                is_workspace_mutating_tool_call(capability),
                expected,
                "{capability:?}"
            );
        }
    }

    #[test]
    fn world_touching_excludes_only_protocol_scopes() {
        let cases = [
            (None, true),
            (Some(ToolSideEffectScope::None), true),
            (Some(ToolSideEffectScope::Network), true),
            (Some(ToolSideEffectScope::Session), false),
            (Some(ToolSideEffectScope::UserInteraction), false),
        ];
        for (side_effect_scope, expected) in cases {
            let capability = ToolCallCapability {
                read_only: None,
                side_effect_scope,
            };
            assert_eq!(is_world_touching_tool_call(capability), expected);
        }
    }

    #[test]
    fn timeout_policy_round_trips_all_three_shapes() {
        let cases = [
            json!({"kind": "none"}),
            json!({"kind": "timed", "defaultMs": 1000, "allowCallOverride": true}),
            json!({"defaultMs": 5, "maxMs": 10, "allowCallOverride": false, "cleanupGraceMs": 2}),
        ];
        for case in cases {
            let policy: ToolTimeoutPolicy = serde_json::from_value(case.clone()).unwrap();
            assert_eq!(serde_json::to_value(policy).unwrap(), case);
        }
    }

    #[test]
    fn ask_options_accept_false_and_session_only() {
        let options: ToolAskOptions =
            serde_json::from_value(json!({"allowAlways": false})).unwrap();
        assert_eq!(options.allow_always, ToolAskAllowAlways::No);
        let options: ToolAskOptions =
            serde_json::from_value(json!({"allowAlways": "session"})).unwrap();
        assert_eq!(
            serde_json::to_value(options).unwrap(),
            json!({"allowAlways": "session"})
        );
        assert!(serde_json::from_value::<ToolAskOptions>(json!({"allowAlways": true})).is_err());
    }
}
