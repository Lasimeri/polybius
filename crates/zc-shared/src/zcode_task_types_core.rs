//! Port of `packages/shared/src/zcode-task-types-core.ts`: the load-bearing types of the task /
//! session projection that the surviving stack still consumes (ZCodeTaskMeta / ZCodeProvider /
//! ZCodeStreamEvent / TraceId / InputId / QueryId / ZCodePersistedMessage(Part) /
//! ZCodeTaskSnapshot / ZCodePlanStep / ZCodePermissionRequest and their dependency closure,
//! including the base types of the realtime transport).
//!
//! A product of the re-home migration (paving the way to delete the old protocol tree).
//! zcode-task-types.ts / task-realtime.ts keep the old protocol compatibility surface and share
//! the core types of this file. They are used across the renderer, the host process and the
//! ZCode agent service.
//!
//! Differences from the TypeScript (the file has only types; these rules shape them):
//! - A literal discriminator (`type: "tool_call"`, `kind: "image"`, `kind: "synthetic"`, ...) is a
//!   field holding a one-variant enum made by [`literal_tag`] (its only variant is `Value`, also
//!   its `Default`), so a struct used on its own still writes its tag.
//! - A union of such structs is an enum made by [`tagged_union`]: it reads the tag once and
//!   deserializes the matching struct; it serializes the struct as is.
//!   `ZCodeStreamEvent` nests `TaskStreamMirrorableEvent` as its `Mirrorable` variant.
//! - The `& { inputId?: InputId }` intersections add nothing: every member already declares
//!   `inputId` except `TaskStreamMirrorBatch` and `ZCodeTaskSnapshotUpdated`, which do not carry
//!   it in Rust.
//! - `x?: T | null` is `zc_json::Maybe<T>`; `T | null` is `Option<T>` written as `null`;
//!   `Record<string, T>` is a key-order-preserving `serde_json::Map<String, Value>`.
//! - Numbers: counts, sizes, tokens and indices are `u64`, epoch timestamps `i64`, and numbers
//!   that may be fractional (durations, rates, money) are `f64` written the JavaScript way through
//!   [`js_number`] / [`js_number_opt`]; a fractional `number | null` is a `serde_json::Number`.
//! - `extends` and `A & B` object types: `ZCodeTaskSendPromptCommand` and
//!   `ZCodeGlmAgentModelStateUpdate` flatten their base; `ZCodeTaskSnapshot` repeats the fields of
//!   `ZCodeSessionFile`; `TaskStreamMirrorOp` flattens its body next to `seq`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use zc_json::maybe::Maybe;

use crate::background_task_controls::ZCodeBackgroundTaskControlItem;
use crate::workspace_purpose::WorkspacePurpose;
use crate::zcode_protocol_legacy_types::{
    ZCodeContextUsageBreakdownItem, ZCodeInteractionRequestOrigin, ZCodePermissionResponse,
    ZCodeSessionActiveTurnKind,
};
use crate::zcode_protocol_v4::snapshot::ErrorAttribution;
use crate::zcode_protocol_v4::tool_display::ToolCallDisplay;

/// Defines a one-variant enum that (de)serializes as exactly one string: the Rust form of a
/// TypeScript string literal type used as a field (a discriminator).
macro_rules! literal_tag {
    ($(#[$meta:meta])* $name:ident => $value:literal) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
        )]
        pub enum $name {
            #[doc = concat!("`\"", $value, "\"`.")]
            #[default]
            #[serde(rename = $value)]
            Value,
        }
    };
}
pub(crate) use literal_tag;

/// Defines a union of structs that carry their own literal tag under one key. Deserializing
/// reads the tag once and parses the matching member (or the `else` member for any other tag);
/// serializing writes the member as is.
macro_rules! tagged_union {
    (
        $(#[$meta:meta])*
        pub enum $name:ident ($key:literal) {
            $( $(#[$vmeta:meta])* $variant:ident($ty:ty) = $tag:literal, )*
        }
        $( else $(#[$fmeta:meta])* $fvariant:ident($fty:ty) )?
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub enum $name {
            $( $(#[$vmeta])* $variant($ty), )*
            $( $(#[$fmeta])* $fvariant($fty), )?
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match self {
                    $( $name::$variant(inner) => inner.serialize(serializer), )*
                    $( $name::$fvariant(inner) => inner.serialize(serializer), )?
                }
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                use serde::de::Error as _;
                let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
                let tag = value
                    .get($key)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                match tag.as_deref() {
                    $(
                        Some($tag) => serde_json::from_value(value)
                            .map($name::$variant)
                            .map_err(D::Error::custom),
                    )*
                    _ => $crate::zcode_task_types_core::tagged_union!(
                        @fallback value, D, $key, $name $(, $fvariant)?
                    ),
                }
            }
        }
    };
    (@fallback $value:ident, $d:ident, $key:literal, $name:ident, $fvariant:ident) => {
        serde_json::from_value($value)
            .map($name::$fvariant)
            .map_err(<$d::Error as serde::de::Error>::custom)
    };
    (@fallback $value:ident, $d:ident, $key:literal, $name:ident) => {
        Err(<$d::Error as serde::de::Error>::custom(concat!(
            "unknown or missing `",
            $key,
            "` of ",
            stringify!($name)
        )))
    };
}
pub(crate) use tagged_union;

/// Serde helpers for a JavaScript `number` held as `f64`: written in its JavaScript form
/// (`14`, never `14.0`; a non-finite value as `null`, like `JSON.stringify`).
pub mod js_number {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Writes `value` as JavaScript would.
    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        match zc_json::number::canonical(*value) {
            Some(number) => number.serialize(serializer),
            None => serializer.serialize_unit(),
        }
    }

    /// Reads any JSON number.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        f64::deserialize(deserializer)
    }
}

/// [`js_number`] for an optional field (pair with `default` and
/// `skip_serializing_if = "Option::is_none"`).
pub mod js_number_opt {
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes the number as JavaScript would (`None` as `null`).
    pub fn serialize<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(number) => super::js_number::serialize(number, serializer),
            None => serializer.serialize_unit(),
        }
    }

    /// Reads an optional JSON number.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<f64>, D::Error> {
        Option::<f64>::deserialize(deserializer)
    }
}

// ---- Observability ----

/// The end-to-end trace id, for logs and the observability chain.
pub type TraceId = String;
/// The attribution id of one user input, for stop / queue / terminal handling.
pub type InputId = String;
/// The semantic attribution id of one real user query, for model request headers and
/// per-question observability.
pub type QueryId = String;

// ---- ZCode Provider ----

/// The supported ZCode agent providers; only glm is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ZCodeProvider {
    /// `glm`.
    #[default]
    #[serde(rename = "glm")]
    Glm,
}

impl ZCodeProvider {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        "glm"
    }
}

/// Why the glm agent model state was updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeGlmAgentModelStateUpdateReason {
    /// The session was initialized.
    SessionInitialized,
    /// The model changed.
    ModelChanged,
    /// The thought level changed.
    ThoughtLevelChanged,
}

/// One option of the glm agent model state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeGlmAgentModelStateOption {
    /// The value.
    pub value: String,
    /// The display name.
    pub name: String,
}

/// The `model` of the glm agent model state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGlmAgentModelStateModel {
    /// The current model value.
    pub current_value: String,
}

/// The `thoughtLevel` of the glm agent model state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGlmAgentModelStateThoughtLevel {
    /// Whether thought levels are available.
    pub enabled: bool,
    /// The current level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_value: Option<String>,
    /// The levels.
    pub options: Vec<ZCodeGlmAgentModelStateOption>,
}

/// The `contextWindow` of the glm agent model state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeGlmAgentModelStateContextWindow {
    /// The context window in tokens.
    pub tokens: u64,
}

/// The payload of a glm agent model state update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGlmAgentModelStateUpdatePayload {
    /// Always 1.
    pub version: u64,
    /// The session.
    pub session_id: String,
    /// Why it was sent.
    pub reason: ZCodeGlmAgentModelStateUpdateReason,
    /// The model.
    pub model: ZCodeGlmAgentModelStateModel,
    /// The thought level.
    pub thought_level: ZCodeGlmAgentModelStateThoughtLevel,
    /// The context window.
    pub context_window: ZCodeGlmAgentModelStateContextWindow,
}

/// The source of an external history migration. Only Claude Code for now; other sources extend
/// this later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeTaskMigrationSource {
    /// `claudeCode`.
    #[serde(rename = "claudeCode")]
    ClaudeCode,
}

/// The status of a `/goal` target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTaskGoalStatus {
    /// Active.
    Active,
    /// Paused.
    Paused,
    /// Stopped by the token budget.
    BudgetLimited,
    /// Complete.
    Complete,
}

/// What changed on a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTaskTargetChangedAction {
    /// Set.
    Set,
    /// Status updated.
    StatusUpdated,
    /// Cleared.
    Cleared,
    /// Usage accounted.
    UsageAccounted,
    /// A run started.
    RunStarted,
    /// A run finished.
    RunFinished,
    /// The summary was updated.
    SummaryUpdated,
}

/// Who changed a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTaskTargetChangedSource {
    /// A command.
    Command,
    /// A tool.
    Tool,
    /// The runtime.
    Runtime,
}

/// The `time` of a goal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeTaskGoalTime {
    /// Created at (epoch ms).
    pub created: i64,
    /// Updated at (epoch ms).
    pub updated: i64,
}

/// A zcode-cli `/goal` target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskGoal {
    /// The session.
    #[serde(rename = "sessionID")]
    pub session_id: String,
    /// The target id.
    #[serde(rename = "targetID")]
    pub target_id: String,
    /// The objective.
    pub objective: String,
    /// The summary title.
    pub summary_title: Option<String>,
    /// The status.
    pub status: ZCodeTaskGoalStatus,
    /// The token budget.
    pub token_budget: Option<u64>,
    /// Tokens used.
    pub tokens_used: u64,
    /// Seconds used.
    #[serde(with = "js_number")]
    pub time_used_seconds: f64,
    /// The input of the active run.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub active_input_id: Maybe<String>,
    /// When the active run started.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub active_run_started_at_ms: Maybe<i64>,
    /// When the active run was last seen.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub active_run_last_seen_at_ms: Maybe<i64>,
    /// Creation and update times.
    pub time: ZCodeTaskGoalTime,
}

/// The statistics of a goal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskGoalStats {
    /// Accumulated seconds of goal runs; from the agent's session_target or the projection of
    /// historical turns.
    #[serde(with = "js_number")]
    pub time_used_seconds: f64,
    /// Accumulated goal tokens; goal accounting first, the agent falls back to historical turns
    /// when needed.
    pub tokens_used: u64,
    /// The goal token budget the user set explicitly; when empty the UI may show the context
    /// window.
    pub token_budget: Option<u64>,
    /// Tokens of the current session context window in use.
    pub context_used: u64,
    /// The capacity of the current session context window.
    pub context_window: u64,
    /// Goal-related historical tool calls.
    pub tool_call_count: u64,
    /// Goal verifier lifecycle rounds triggered; not the same as ordinary runtime turns or user
    /// continuations.
    pub iteration_count: u64,
}

/// A goal verification result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGoalVerification {
    /// The next action.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub next_action: Maybe<String>,
    /// Passed.
    pub passed: bool,
    /// The reason.
    pub reason: String,
}

/// The status of a goal verification timeline entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeGoalVerificationTimelineStatus {
    /// Started.
    Started,
    /// Completed.
    Completed,
    /// Failed closed.
    FailedClosed,
    /// Cancelled.
    Cancelled,
}

literal_tag!(
    /// `kind: "synthetic"` of a timeline meta.
    ZCodeSyntheticKind => "synthetic"
);
literal_tag!(
    /// `display: "separator"` of a timeline meta.
    ZCodeSeparatorDisplay => "separator"
);
literal_tag!(
    /// `type: "goal_verification"`.
    ZCodeGoalVerificationTimelineType => "goal_verification"
);

/// A goal verification divider in the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGoalVerificationTimelineMeta {
    /// Always 1.
    pub version: u64,
    /// Always `synthetic`.
    pub kind: ZCodeSyntheticKind,
    /// Always `goal_verification`.
    #[serde(rename = "type")]
    pub type_: ZCodeGoalVerificationTimelineType,
    /// Always `separator`.
    pub display: ZCodeSeparatorDisplay,
    /// The target.
    pub target_id: String,
    /// The verification.
    pub verification_id: String,
    /// The status.
    pub status: ZCodeGoalVerificationTimelineStatus,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ZCodeGoalVerification>,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<u64>,
    /// The verifier divider anchors to the assistant message that completed this round's
    /// output, not drifting by time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_assistant_message_id: Option<String>,
    /// Helps restore the boundary semantics of the same turn; old history may lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_turn_id: Option<String>,
    /// Started at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// Updated at.
    pub updated_at: i64,
}

/// The source of a todo group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTodoGroupSource {
    /// A goal iteration.
    GoalIteration,
    /// The session.
    Session,
}

/// A group of todos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTodoGroup {
    /// The group id.
    pub id: String,
    /// The source.
    pub source: ZCodeTodoGroupSource,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<u64>,
    /// The target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// Started at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// Updated at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    /// The todos.
    pub todos: Vec<ZCodePlanStep>,
}

/// A target change patch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskGoalChangedPatch {
    /// What changed.
    pub action: ZCodeTaskTargetChangedAction,
    /// Who changed it.
    pub source: ZCodeTaskTargetChangedSource,
    /// The new target; `null` when cleared.
    pub target: Option<ZCodeTaskGoal>,
    /// The previous target.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub previous_target: Maybe<ZCodeTaskGoal>,
}

// ---- ZCode task modes ----

/// The mode of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZCodeTaskMode {
    /// `default`.
    Default,
    /// `yolo`.
    Yolo,
    /// `guarded`.
    Guarded,
    /// `plan`.
    Plan,
    /// `edit`.
    Edit,
    /// `acceptEdits`.
    AcceptEdits,
    /// `auto`.
    Auto,
    /// `dontAsk`.
    DontAsk,
    /// `bypassPermissions`.
    BypassPermissions,
    /// `autoEdit`.
    AutoEdit,
    /// `build`.
    Build,
}

/// The run type of an off-peak task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeOffPeakRunType {
    /// The first run.
    Init,
    /// A resumed run.
    Resume,
}

/// The source attribution of one automatic input turn; the two background business
/// identities never exist together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum ZCodeBackgroundTurnAttribution {
    /// Started by an automation.
    Automation {
        /// The automation.
        automation_id: String,
    },
    /// Started by an off-peak task.
    OffPeak {
        /// The off-peak task.
        off_peak_task_id: String,
        /// The run type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        off_peak_run_type: Option<ZCodeOffPeakRunType>,
    },
    /// No background identity.
    None {},
}

/// The runtime status of a task in the current workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZCodeTaskRuntimeStatus {
    /// Idle.
    Idle,
    /// Creating.
    Creating,
    /// Not ready.
    NotReady,
    /// Restoring.
    Restoring,
    /// Ready.
    Ready,
    /// Streaming.
    Streaming,
    /// Completed.
    Completed,
    /// Failed.
    Failed,
}

/// The persisted task status: the result of the last prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTaskPersistStatus {
    /// Running.
    Running,
    /// Completed.
    Completed,
    /// Ended with an error.
    Error,
}

/// The last error of a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskLastError {
    /// The attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The message.
    pub message: String,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<TraceId>,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

literal_tag!(
    /// `kind: "image"`.
    ZCodePromptImageKind => "image"
);
literal_tag!(
    /// `kind: "file"`.
    ZCodePromptFileKind => "file"
);
literal_tag!(
    /// `kind: "audio"`.
    ZCodePromptAudioKind => "audio"
);
literal_tag!(
    /// `kind: "video"`.
    ZCodePromptVideoKind => "video"
);
literal_tag!(
    /// `kind: "pdf"`.
    ZCodePromptPdfKind => "pdf"
);

/// An image attachment of a prompt. Small images go as agent image blocks; local files / large
/// images prefer `localPath`, letting the agent read them by its own thresholds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePromptImageAttachment {
    /// Always `image`.
    pub kind: ZCodePromptImageKind,
    /// The file name.
    pub filename: String,
    /// The MIME type.
    pub mime_type: String,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The agent ImageContent carries mimeType separately, so only the pure base64 body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    /// The real local path on the desktop; large images no longer go into the protocol body
    /// and are handled by path on the agent side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// Where a file attachment came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZCodePromptFileSourceKind {
    /// Written to disk from a long text paste; the agent treats it as a temporary file only.
    ClipboardText,
    /// Topic history.
    TopicHistory,
}

/// A file attachment of a prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePromptFileAttachment {
    /// Always `file`.
    pub kind: ZCodePromptFileKind,
    /// The file name.
    pub filename: String,
    /// The MIME type.
    pub mime_type: String,
    /// The size.
    pub size_bytes: u64,
    /// The attachment source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<ZCodePromptFileSourceKind>,
    /// The number of messages (topic history).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_count: Option<u64>,
    /// Fallback for old versions / environments without paths; the new desktop GUI no longer
    /// sends base64 for ordinary files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    /// Small text fallback without a local path; with localPath the agent reads it itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_content: Option<String>,
    /// The local path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// An audio attachment of a prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePromptAudioAttachment {
    /// Always `audio`.
    pub kind: ZCodePromptAudioKind,
    /// The file name.
    pub filename: String,
    /// The MIME type.
    pub mime_type: String,
    /// The agent AudioContent carries mimeType separately, so only the pure base64 body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    /// The local path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// A video attachment: small web videos go as dataBase64, the desktop prefers zero-copy
/// localPath.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePromptVideoAttachment {
    /// Always `video`.
    pub kind: ZCodePromptVideoKind,
    /// The file name.
    pub filename: String,
    /// The MIME type.
    pub mime_type: String,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The pure base64 body; mimeType travels in its own field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    /// The real local path on the desktop; the agent reads it by path and checks the size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// A PDF attachment of a prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePromptPdfAttachment {
    /// Always `pdf`.
    pub kind: ZCodePromptPdfKind,
    /// The file name.
    pub filename: String,
    /// The MIME type.
    pub mime_type: String,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The base64 body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    /// The local path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

tagged_union! {
    /// The attachment kinds a prompt supports.
    pub enum ZCodePromptAttachment("kind") {
        /// An image.
        Image(ZCodePromptImageAttachment) = "image",
        /// Audio.
        Audio(ZCodePromptAudioAttachment) = "audio",
        /// A video.
        Video(ZCodePromptVideoAttachment) = "video",
        /// A PDF.
        Pdf(ZCodePromptPdfAttachment) = "pdf",
        /// A file.
        File(ZCodePromptFileAttachment) = "file",
    }
}

// ---- Task metadata ----

/// The automatic resolution of a pending interaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ZCodeTaskInteractionAutoResolution {
    /// Counting down, not visible yet.
    HiddenGrace {
        /// Started at.
        started_at: i64,
        /// When it becomes visible.
        visible_at: i64,
        /// The deadline.
        deadline_at: i64,
    },
    /// Counting down, visible.
    VisibleCountdown {
        /// Started at.
        started_at: i64,
        /// When it became visible.
        visible_at: i64,
        /// The deadline.
        deadline_at: i64,
    },
    /// Snoozed.
    Snoozed {
        /// Started at.
        started_at: i64,
        /// When it was snoozed.
        snoozed_at: i64,
    },
}

/// The kind of a pending interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZCodeTaskPendingInteractionKind {
    /// A permission request.
    Permission,
    /// A user input request.
    UserInput,
}

/// The blocking interaction at the head of a task's queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskPendingInteraction {
    /// The interaction.
    pub interaction_id: String,
    /// Its kind.
    pub kind: ZCodeTaskPendingInteractionKind,
    /// The light tool identity sent by sessions-index; old summaries may lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The automatic resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_resolution: Option<ZCodeTaskInteractionAutoResolution>,
}

/// The metadata of a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskMeta {
    /// The UI taskId equals the ZCode agent sessionId, for list selection, log correlation and
    /// session restore.
    pub task_id: String,
    /// The session / task level trace id, not used to tell single user inputs apart.
    pub trace_id: TraceId,
    /// The title (user input or cut from the first message).
    pub title: String,
    /// Whether the user overrode the title by hand.
    ///
    /// A running agent keeps pushing generated titles; the UI must know the current title is a
    /// manual name so updates of status / target / updatedAt do not briefly wash it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_overridden: Option<bool>,
    /// The absolute workspace path.
    pub workspace_path: String,
    /// The stable identity of a remote workspace (authority + canonicalPath).
    ///
    /// Persisting by workspacePath alone writes "same path, different remote host" into one
    /// directory, cross-reading task lists, snapshots and logs; workspaceIdentity isolates them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// Used by the controller / renderer task list projection; no part of the workspace
    /// identity or persistence key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The readable name of the source directory; the UI falls back to sourceServerId.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_display_name: Option<String>,
    /// The app-owned workspace category; project by default, no part of workspaceKey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
    /// Created at.
    pub created_at: i64,
    /// Updated at.
    pub updated_at: i64,
    /// The mode.
    pub mode: ZCodeTaskMode,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The task-level reasoning effort.
    ///
    /// Switching effort inside an active task by writing only the workspace settings.json would
    /// change other tasks of the same workspace; changing only the session lets the next prompt
    /// be pushed back by the workspace default. So the task-local thoughtLevel is persisted on
    /// its own and replayed to the session before sending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    /// The epoch at which this task last confirmed alignment with the workspace runtime
    /// baseline.
    ///
    /// Judging "should the current task model be overridden" by workspacePreferredModel alone
    /// mistook an in-task model switch within the same supplier for a global convergence and
    /// changed other tasks. runtimeEpoch tells "the task keeps its own model" from "the runtime
    /// baseline really changed and must converge".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_epoch: Option<u64>,
    /// The agent provider used to create this task; absent means "glm" (old data).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ZCodeProvider>,
    /// The migration source; empty for ordinary new tasks, identifies imported Claude Code
    /// history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_source: Option<ZCodeTaskMigrationSource>,
    /// The cron identity: which automation this session belongs to.
    ///
    /// It must live on the shared ZCodeTaskMeta for the persistence layer, the V4 UI and the
    /// service contract alike, so a persisted field is never unreachable through the types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron_automation_id: Option<String>,
    /// The off-peak identity: which off-peak task this session / phantom row belongs to. A
    /// sibling of cronAutomationId (off-peak does not reuse the cron mark); the row id is the
    /// sessionId preallocated at creation, constant from creation to run, for the moon icon and
    /// system grouping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_peak_task_id: Option<String>,
    /// A fork keeps its source taskId, for localized title fallbacks and tracing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from_task_id: Option<String>,
    /// When an unread task was last marked or produced unread, keeping the blue dot across
    /// restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_at: Option<i64>,
    /// The persisted status: the result of the last prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ZCodeTaskPersistStatus>,
    /// The blocking interaction summary at the queue head from sessions-index, for side bar
    /// status of unopened background tasks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_interaction: Option<ZCodeTaskPendingInteraction>,
    /// The displayable reason of the last failure.
    ///
    /// When the phone remote disconnects, a realtime task_error may never arrive; recovery only
    /// sees meta.status=error without the error text, and the user thinks the send never
    /// happened. So the failure reason is persisted with the task meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<ZCodeTaskLastError>,
    /// The task-level history repair state, avoiding one-off migrations on every snapshot read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair_state: Option<ZCodeTaskRepairState>,
    /// The task-level file change summary, for lists / titles only; real rollback goes by
    /// fileChanges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_summary: Option<ZCodeTaskChangeSummary>,
    /// The zcode-cli /goal target; null means explicitly cleared.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub target: Maybe<ZCodeTaskGoal>,
}

/// The history repair state of a task.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskRepairState {
    /// The version of the repair that fills historical snapshot assistant bodies from Claude's
    /// native logs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_native_snapshot_assistant_content_version: Option<u64>,
    /// The version of the repair that fills historical snapshot subagent tool blocks from
    /// Codex's native logs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_native_snapshot_subagent_tools_version: Option<u64>,
}

/// The file change summary of a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskChangeSummary {
    /// Unique files touched in the whole task.
    pub file_count: u64,
    /// Lines added, aggregated over the final file results.
    pub added: u64,
    /// Lines removed, aggregated over the final file results.
    pub removed: u64,
    /// The touched files.
    pub files: Vec<ZCodeTaskChangedFileSummary>,
}

/// One touched file of a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskChangedFileSummary {
    /// The path.
    pub path: String,
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
    /// How many times the file was written in this task.
    pub write_count: u64,
    /// Which turn wrote it last; the rollback button reuses it.
    pub last_turn_index: u64,
}

// ---- ZCode configuration and command types ----

/// The type of a config option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeConfigOptionType {
    /// A select.
    Select,
    /// A boolean.
    Boolean,
}

/// The current value of a config option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeConfigValue {
    /// A string value.
    String(String),
    /// A boolean value.
    Bool(bool),
}

/// The UI projection of a ZCode configOption (from the session/new response).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeConfigOption {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// mode | model | thought_level | custom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The type.
    #[serde(rename = "type")]
    pub type_: ZCodeConfigOptionType,
    /// The current value.
    pub current_value: ZCodeConfigValue,
    /// The options when type === "select".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ZCodeConfigSelectValue>>,
}

/// Where a select value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeConfigSelectValueOrigin {
    /// The native model list.
    Native,
    /// Injected by the session side.
    Injected,
}

/// One value of a select config option.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeConfigSelectValue {
    /// The value.
    pub value: String,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The value source: the native model list or a session-injected item (for UI dedupe and
    /// display control).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeConfigSelectValueOrigin>,
    /// The supplier / group id of a model option, for provider -> model grouping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_provider_id: Option<String>,
    /// The supplier / group display name of a model option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_provider_name: Option<String>,
    /// Absent means the capability is unknown; an empty array means known to have no
    /// reasoning levels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_thought_levels: Option<Vec<String>>,
    /// The default reasoning level declared by the model catalog, not a user choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_default_thought_level: Option<String>,
}

/// The source of a slash command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeSlashCommandSource {
    /// Built in.
    Builtin,
    /// Custom.
    Custom,
}

/// A slash command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSlashCommand {
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The input hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_hint: Option<String>,
    /// The source; old protocols may leave it empty, and clients treat that as builtin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ZCodeSlashCommandSource>,
}

/// One task mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeTaskModeInfo {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

// ---- ZCode stream events (host -> renderer) ----

tagged_union! {
    /// The stream events a task stream mirror can carry (`TaskStreamMirrorableEvent`). Every
    /// member is boxed: the members differ in size by several hundred bytes.
    pub enum TaskStreamMirrorableEvent("type") {
        /// `agent_message_chunk`.
        AgentMessageChunk(Box<ZCodeAgentMessageChunk>) = "agent_message_chunk",
        /// `agent_thought_chunk`.
        AgentThoughtChunk(Box<ZCodeAgentThoughtChunk>) = "agent_thought_chunk",
        /// `tool_call`.
        ToolCall(Box<ZCodeToolCall>) = "tool_call",
        /// `tool_call_update`.
        ToolCallUpdate(Box<ZCodeToolCallUpdate>) = "tool_call_update",
        /// `plan`.
        Plan(Box<ZCodePlan>) = "plan",
        /// `permission_request`.
        PermissionRequest(Box<ZCodePermissionRequest>) = "permission_request",
        /// `permission_response`.
        PermissionResponse(Box<ZCodeTaskPermissionResponse>) = "permission_response",
        /// `elicitation_request`.
        ElicitationRequest(Box<ZCodeElicitationRequest>) = "elicitation_request",
        /// `elicitation_response`.
        ElicitationResponse(Box<ZCodeElicitationResponse>) = "elicitation_response",
        /// `task_complete`.
        TaskComplete(Box<ZCodeTaskComplete>) = "task_complete",
        /// `task_run_started`.
        TaskRunStarted(Box<ZCodeTaskRunStarted>) = "task_run_started",
        /// `task_warning`.
        TaskWarning(Box<ZCodeTaskWarning>) = "task_warning",
        /// `task_error`.
        TaskError(Box<ZCodeTaskError>) = "task_error",
        /// `config_option_update`.
        ConfigOptionUpdate(Box<ZCodeConfigOptionUpdate>) = "config_option_update",
        /// `available_commands_update`.
        AvailableCommandsUpdate(Box<ZCodeAvailableCommandsUpdate>) = "available_commands_update",
        /// `mode_update`.
        ModeUpdate(Box<ZCodeModeUpdate>) = "mode_update",
        /// `session_info_update`.
        SessionInfoUpdate(Box<ZCodeSessionInfoUpdate>) = "session_info_update",
        /// `goal_verification_update`.
        GoalVerificationUpdate(Box<ZCodeGoalVerificationUpdate>) = "goal_verification_update",
        /// `task_token_usage_delta`.
        TaskTokenUsageDelta(Box<ZCodeTaskTokenUsageDelta>) = "task_token_usage_delta",
        /// `task_network_debug_status`.
        TaskNetworkDebugStatus(Box<ZCodeTaskNetworkDebugStatus>) = "task_network_debug_status",
        /// `usage_update`.
        UsageUpdate(Box<ZCodeUsageUpdate>) = "usage_update",
        /// `background_bash_jobs_update`.
        BackgroundTaskControlItemsUpdate(Box<ZCodeBackgroundTaskControlItemsUpdate>) =
            "background_bash_jobs_update",
    }
}

tagged_union! {
    /// Every stream event (`ZCodeStreamEvent`): the mirrorable ones plus those a mirror does not
    /// carry.
    pub enum ZCodeStreamEvent("type") {
        /// `glm_agent_model_state_update`.
        GlmAgentModelStateUpdate(ZCodeGlmAgentModelStateUpdate) = "glm_agent_model_state_update",
        /// `goal_iteration_started`.
        GoalIterationStarted(ZCodeGoalIterationStarted) = "goal_iteration_started",
        /// `turn_steer_queued`.
        TurnSteerQueued(ZCodeTurnSteerQueued) = "turn_steer_queued",
        /// `turn_steer_status`.
        TurnSteerStatus(ZCodeTurnSteerStatus) = "turn_steer_status",
        /// `task_stream_mirror_batch`.
        TaskStreamMirrorBatch(TaskStreamMirrorBatch) = "task_stream_mirror_batch",
        /// `task_snapshot_updated`.
        TaskSnapshotUpdated(ZCodeTaskSnapshotUpdated) = "task_snapshot_updated",
    }
    else
    /// Any mirrorable event.
    Mirrorable(TaskStreamMirrorableEvent)
}

/// Where a turn steer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTurnSteerSource {
    /// Feedback on a plan approval.
    PlanApprovalFeedback,
    /// Feedback refining a workflow.
    WorkflowRefineFeedback,
}

/// The command kind of a turn steer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZCodeTurnSteerCommandKind {
    /// Send text.
    SendText,
    /// Send a goal command.
    SendGoalCommand,
    /// Compact.
    Compact,
}

literal_tag!(
    /// `type: "turn_steer_queued"`.
    ZCodeTurnSteerQueuedType => "turn_steer_queued"
);

/// A turn steer was queued.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTurnSteerQueued {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTurnSteerQueuedType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The pending input.
    pub pending_input_id: String,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The command kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_kind: Option<ZCodeTurnSteerCommandKind>,
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ZCodeTurnSteerSource>,
    /// The target turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_turn_id: Option<String>,
    /// The content.
    pub content: String,
    /// The raw payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

/// The outcome of queued turn steers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTurnSteerStatusValue {
    /// Drained into the turn.
    Drained,
    /// Discarded.
    Discarded,
    /// Rejected.
    Rejected,
}

literal_tag!(
    /// `type: "turn_steer_status"`.
    ZCodeTurnSteerStatusType => "turn_steer_status"
);

/// The status of turn steers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTurnSteerStatus {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTurnSteerStatusType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The queries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_ids: Option<Vec<QueryId>>,
    /// The status.
    pub status: ZCodeTurnSteerStatusValue,
    /// The pending inputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_input_ids: Option<Vec<String>>,
    /// The injected messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub injected_message_ids: Option<Vec<String>>,
    /// The target turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_turn_id: Option<String>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The raw payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

literal_tag!(
    /// `type: "agent_message_chunk"`.
    ZCodeAgentMessageChunkType => "agent_message_chunk"
);

/// A chunk of the agent's message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAgentMessageChunk {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeAgentMessageChunkType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The parent toolCallId; null means the main agent body.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub parent_tool_use_id: Maybe<String>,
    /// The agent messageId; ZCode synthetic timeline messages upsert by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The content.
    pub content: String,
    /// The synthetic timeline meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zcode_timeline: Option<ZCodeTimelineMeta>,
}

literal_tag!(
    /// `type: "agent_thought_chunk"`.
    ZCodeAgentThoughtChunkType => "agent_thought_chunk"
);

/// A chunk of the agent's thinking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAgentThoughtChunk {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeAgentThoughtChunkType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The parent toolCallId; null means the main agent thinking.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub parent_tool_use_id: Maybe<String>,
    /// The content.
    pub content: String,
}

/// The status of a timeline entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTimelineStatus {
    /// Started.
    Started,
    /// Retrying.
    Retrying,
    /// Skipped.
    Skipped,
    /// Completed.
    Completed,
    /// Failed.
    Failed,
    /// Interrupted.
    Interrupted,
}

/// What triggered a compaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTimelineTrigger {
    /// Manual.
    Manual,
    /// Automatic.
    Auto,
    /// Reactive.
    Reactive,
    /// Partial.
    Partial,
    /// Session memory.
    SessionMemory,
}

/// The real compaction boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeContextCompactionTimelinePhase {
    /// A standalone turn.
    StandaloneTurn,
    /// Before a request.
    PreRequest,
    /// In the middle of a turn.
    MidTurn,
    /// Reactive.
    Reactive,
}

tagged_union! {
    /// Synthetic timeline metadata.
    pub enum ZCodeTimelineMeta("type") {
        /// `context_compaction`.
        ContextCompaction(ZCodeContextCompactionTimelineMeta) = "context_compaction",
        /// `goal_verification`.
        GoalVerification(ZCodeGoalVerificationTimelineMeta) = "goal_verification",
        /// `session_fork`.
        SessionFork(ZCodeSessionForkTimelineMeta) = "session_fork",
    }
}

literal_tag!(
    /// `type: "context_compaction"`.
    ZCodeContextCompactionTimelineType => "context_compaction"
);

/// A context compaction divider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeContextCompactionTimelineMeta {
    /// Always 1.
    pub version: u64,
    /// Always `synthetic`.
    pub kind: ZCodeSyntheticKind,
    /// Always `context_compaction`.
    #[serde(rename = "type")]
    pub type_: ZCodeContextCompactionTimelineType,
    /// The operation.
    pub operation_id: String,
    /// The status.
    pub status: ZCodeTimelineStatus,
    /// The trigger.
    pub trigger: ZCodeTimelineTrigger,
    /// Always `separator`.
    pub display: ZCodeSeparatorDisplay,
    /// `/compact` renders an optimistic bar locally first and the agent lifecycle event comes
    /// later; inputId merges the two, so one compaction does not show "compacting" and then
    /// append an extra "compacted".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// A retry after failure keeps the user's original `/compact ...` command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Replace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<bool>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_id: Option<String>,
    /// The summary message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_message_id: Option<String>,
    /// Tokens before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_compact_token_count: Option<u64>,
    /// Tokens after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_compact_token_count: Option<u64>,
    /// True tokens after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_post_compact_token_count: Option<u64>,
    /// The attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u64>,
    /// The maximum attempts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<u64>,
    /// The compaction phase tells real boundaries (mid_turn / pre_request ...) apart, so UI and
    /// e2e need not guess from text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<ZCodeContextCompactionTimelinePhase>,
    /// Started at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
}

literal_tag!(
    /// `type: "session_fork"`.
    ZCodeSessionForkTimelineType => "session_fork"
);

/// A session fork divider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionForkTimelineMeta {
    /// Always 1.
    pub version: u64,
    /// Always `synthetic`.
    pub kind: ZCodeSyntheticKind,
    /// Always `session_fork`.
    #[serde(rename = "type")]
    pub type_: ZCodeSessionForkTimelineType,
    /// Always `separator`.
    pub display: ZCodeSeparatorDisplay,
    /// The parent session.
    pub parent_session_id: String,
    /// The target message.
    pub target_message_id: String,
    /// A pure conversation fork has no workspace checkpoint; the UI jumps back to the parent
    /// message by targetMessageId only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    /// Restored files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_file_count: Option<u64>,
}

literal_tag!(
    /// `component: "mcp"`.
    ZCodeMcpComponent => "mcp"
);

/// The plugin metadata of a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeToolPluginMetadata {
    /// The plugin.
    pub plugin_id: String,
    /// Always `mcp`.
    pub component: ZCodeMcpComponent,
}

/// Where a skill comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeSkillSource {
    /// Agents.
    Agents,
    /// ZCode.
    Zcode,
    /// Bundled.
    Bundled,
    /// A plugin.
    Plugin,
    /// Remote.
    Remote,
}

/// The resolved skill metadata of a tool call; only for telemetry attribution.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeToolSkillMetadata {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The qualified name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualified_name: Option<String>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ZCodeSkillSource>,
}

literal_tag!(
    /// `type: "tool_call"`.
    ZCodeToolCallType => "tool_call"
);

/// A tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeToolCall {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeToolCallType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The tool call id.
    pub tool_id: String,
    /// The parent toolCallId; null means started directly by the main agent.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub parent_tool_use_id: Maybe<String>,
    /// The tool input.
    #[serde(default)]
    pub input: Value,
    /// The fixed ZCode tool name; separates the tool identity from the historical kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The historical category; usually equals toolName in the current ZCode stream.
    pub kind: String,
    /// agent ToolCall.title, the readable title of the current tool action.
    pub title: String,
    /// The raw agent ToolCall payload; the reference when debugging protocol fields.
    #[serde(default)]
    pub raw: Value,
    /// The plugin metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_metadata: Option<ZCodeToolPluginMetadata>,
    /// The resolved skill metadata; only for telemetry attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_metadata: Option<ZCodeToolSkillMetadata>,
}

/// The status of a tool call update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeToolCallUpdateStatus {
    /// Pending.
    Pending,
    /// In progress.
    InProgress,
    /// Completed.
    Completed,
    /// Failed.
    Failed,
    /// Denied.
    Denied,
    /// Stopped.
    Stopped,
}

literal_tag!(
    /// `type: "tool_call_update"`.
    ZCodeToolCallUpdateType => "tool_call_update"
);

/// An update of a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeToolCallUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeToolCallUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The tool call id.
    pub tool_id: String,
    /// The parent toolCallId; null means started directly by the main agent.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub parent_tool_use_id: Maybe<String>,
    /// The status.
    pub status: ZCodeToolCallUpdateStatus,
    /// agent ToolCallUpdate.title, optional; may be empty when the agent did not update it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The fixed ZCode tool name; a ToolCallResult may carry only toolId, and the service layer
    /// fills it from the cache of the earlier call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The historical category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The tool input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// The tool content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The raw agent ToolCallUpdate payload.
    #[serde(default)]
    pub raw: Value,
    /// The plugin metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_metadata: Option<ZCodeToolPluginMetadata>,
    /// The resolved skill metadata; only for telemetry attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_metadata: Option<ZCodeToolSkillMetadata>,
}

literal_tag!(
    /// `type: "plan"`.
    ZCodePlanType => "plan"
);

/// A plan update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePlan {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodePlanType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The steps.
    pub steps: Vec<ZCodePlanStep>,
}

/// The status of a plan step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodePlanStepStatus {
    /// Pending.
    Pending,
    /// In progress.
    InProgress,
    /// Completed.
    Completed,
}

/// One plan step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePlanStep {
    /// The id.
    pub id: String,
    /// The title.
    pub title: String,
    /// The status.
    pub status: ZCodePlanStepStatus,
}

literal_tag!(
    /// `type: "permission_request"`.
    ZCodePermissionRequestType => "permission_request"
);

/// A permission request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePermissionRequest {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodePermissionRequestType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The request.
    pub request_id: String,
    /// The description.
    pub description: String,
    /// The kind.
    pub kind: String,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The options.
    pub options: Vec<ZCodePermissionOption>,
    /// Whether a V4 permission allows user feedback with Deny.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_text: Option<bool>,
    /// The origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The confirmation preview the tool reports, reusing the display projection of the tool
    /// call row (the same bounded shape). Absent = a plain text ask (the legacy v3 chain strips
    /// the field explicitly).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolCallDisplay>,
    /// The raw agent RequestPermissionRequest.toolCall payload.
    #[serde(default)]
    pub raw: Value,
}

literal_tag!(
    /// `type: "permission_response"`.
    ZCodeTaskPermissionResponseType => "permission_response"
);

/// A permission response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskPermissionResponse {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskPermissionResponseType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The request.
    pub request_id: String,
    /// The chosen option.
    pub option_id: String,
    /// The response.
    pub response: ZCodePermissionResponse,
}

/// One option of a permission request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePermissionOption {
    /// The option.
    pub option_id: String,
    /// The kind.
    pub kind: String,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The response.
    pub response: ZCodePermissionResponse,
}

literal_tag!(
    /// `type: "elicitation_request"`.
    ZCodeElicitationRequestType => "elicitation_request"
);

/// A ZCode elicitation request, for tools that need user interaction such as AskUserQuestion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeElicitationRequest {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeElicitationRequestType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The request.
    pub request_id: String,
    /// The message.
    pub message: String,
    /// The header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// The options.
    pub options: Vec<ZCodeElicitationOption>,
    /// Multi select.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
    /// The multi-question structure of AskUserQuestion; when present the UI collects all
    /// answers at once in tabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<ZCodeElicitationQuestion>>,
    /// The current question index synced by the remote control chain, keeping AskUserQuestion
    /// progress across devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_question_index: Option<u64>,
    /// Draft answers synced by the remote control chain, keyed answer_0 / answer_1
    /// (`Record<string, string[]>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_drafts: Option<Map<String, Value>>,
    /// The origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The raw ElicitationSchema payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
}

/// One ZCode elicitation question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeElicitationQuestion {
    /// The question.
    pub question: String,
    /// The header.
    pub header: String,
    /// The options.
    pub options: Vec<ZCodeElicitationOption>,
    /// Multi select.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
}

/// One ZCode elicitation option.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeElicitationOption {
    /// The value.
    pub value: String,
    /// The label.
    pub label: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The action of an elicitation response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeElicitationAction {
    /// Accept.
    Accept,
    /// Decline.
    Decline,
    /// Cancel.
    Cancel,
}

literal_tag!(
    /// `type: "elicitation_response"`.
    ZCodeElicitationResponseType => "elicitation_response"
);

/// A ZCode elicitation response event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeElicitationResponse {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeElicitationResponseType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The request.
    pub request_id: String,
    /// The action.
    pub action: ZCodeElicitationAction,
    /// The content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Map<String, Value>>,
}

literal_tag!(
    /// `type: "task_complete"`.
    ZCodeTaskCompleteType => "task_complete"
);

/// A task completed a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskComplete {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskCompleteType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The stop reason.
    pub stop_reason: String,
    /// The usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ZCodeUsage>,
}

/// Where an input came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeInputOrigin {
    /// The desktop.
    Desktop,
    /// A phone.
    Mobile,
}

literal_tag!(
    /// `type: "task_run_started"`.
    ZCodeTaskRunStartedType => "task_run_started"
);

/// A task run started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskRunStarted {
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_origin: Option<ZCodeInputOrigin>,
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskRunStartedType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// Started at.
    pub started_at: i64,
}

literal_tag!(
    /// `type: "goal_iteration_started"`.
    ZCodeGoalIterationStartedType => "goal_iteration_started"
);

/// A goal iteration started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGoalIterationStarted {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeGoalIterationStartedType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// Started at.
    pub started_at: i64,
}

literal_tag!(
    /// `type: "task_error"`.
    ZCodeTaskErrorType => "task_error"
);

/// A task error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskError {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskErrorType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The error text.
    pub error: String,
    /// The code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
}

literal_tag!(
    /// `type: "task_warning"`.
    ZCodeTaskWarningType => "task_warning"
);

/// A task warning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskWarning {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskWarningType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The warning text.
    pub warning: String,
    /// The code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Token usage.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeUsage {
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Total tokens.
    pub total_tokens: u64,
    /// Reasoning / thinking tokens; matches the agent's `thoughtTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,
    /// Input tokens served from the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<u64>,
    /// Input tokens written to the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_write_input_tokens: Option<u64>,
}

/// The cache usage of the context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeContextCacheUsage {
    /// Input tokens of the latest main turn reported by the provider.
    pub input_tokens: u64,
    /// Cache-hit tokens of the latest main turn reported by the provider.
    pub cache_read_tokens: u64,
    /// Cache-write tokens of the latest main turn reported by the provider.
    pub cache_write_tokens: u64,
    /// The cache hit rate of the latest main turn provider usage; null when unknown.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub latest_hit_rate: Maybe<Number>,
    /// Main turn requests in the cumulative average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_rate_request_count: Option<u64>,
    /// Total main turn input tokens in the cumulative average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_input_tokens: Option<u64>,
    /// Total main turn cache read tokens in the cumulative average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cache_read_tokens: Option<u64>,
    /// Total main turn cache write tokens in the cumulative average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cache_write_tokens: Option<u64>,
    /// The cumulative average cache hit rate of main turns normalized by the agent; null when
    /// unknown.
    pub hit_rate: Option<Number>,
}

literal_tag!(
    /// `type: "task_token_usage_delta"`.
    ZCodeTaskTokenUsageDeltaType => "task_token_usage_delta"
);

/// The cumulative token delta of a task pushed by the agent after each model request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskTokenUsageDelta {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskTokenUsageDeltaType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The stable dedupe key, usually from the ZCode Protocol eventId.
    pub event_key: String,
    /// The event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    /// The query source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
    /// The usage.
    pub usage: ZCodeUsage,
}

/// The type of a network debug status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTaskNetworkDebugStatusType {
    /// A model request started.
    ModelRequestStarted,
    /// A model request completed.
    ModelRequestCompleted,
    /// A model request failed.
    ModelRequestFailed,
    /// A model retry was scheduled.
    ModelRetryScheduled,
    /// A model stream stalled.
    ModelStreamStalled,
}

literal_tag!(
    /// `type: "task_network_debug_status"`.
    ZCodeTaskNetworkDebugStatusTag => "task_network_debug_status"
);

/// An agent model network status debug event; only meta information and redacted headers, no
/// response body or data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskNetworkDebugStatus {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskNetworkDebugStatusTag,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The dedupe key.
    pub event_key: String,
    /// The event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    /// The status type.
    pub status_type: ZCodeTaskNetworkDebugStatusType,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// The provider kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_kind: Option<String>,
    /// The transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<String>,
    /// The base URL.
    #[serde(rename = "baseURL", default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// The query source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
    /// The attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u64>,
    /// The maximum attempts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<u64>,
    /// The next attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_attempt: Option<u64>,
    /// Retryable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// The HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<u64>,
    /// The duration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// The delay.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub delay_ms: Option<f64>,
    /// The idle time.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub idle_ms: Option<f64>,
    /// The timeout.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub timeout_ms: Option<f64>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The timestamp text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The redacted request headers (`Record<string, string>`).
    pub request_headers: Map<String, Value>,
    /// The redacted response headers (`Record<string, string>`).
    pub response_headers: Map<String, Value>,
    /// The number of request headers.
    pub request_header_count: u64,
    /// The number of response headers.
    pub response_header_count: u64,
}

// ---- Further stream event types ----

literal_tag!(
    /// `type: "config_option_update"`.
    ZCodeConfigOptionUpdateType => "config_option_update"
);

/// The agent pushes a configuration change (such as a model downgrade on a rate limit, or a
/// linked mode change).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeConfigOptionUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeConfigOptionUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The options.
    pub config_options: Vec<ZCodeConfigOption>,
}

literal_tag!(
    /// `type: "glm_agent_model_state_update"`.
    ZCodeGlmAgentModelStateUpdateType => "glm_agent_model_state_update"
);

/// zcode-cli / GLM agent only: after a model change, syncs the thought level options and the
/// context window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGlmAgentModelStateUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeGlmAgentModelStateUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The inherited payload fields.
    #[serde(flatten)]
    pub payload: ZCodeGlmAgentModelStateUpdatePayload,
}

literal_tag!(
    /// `type: "available_commands_update"`.
    ZCodeAvailableCommandsUpdateType => "available_commands_update"
);

/// The agent pushes the available slash commands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAvailableCommandsUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeAvailableCommandsUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The commands.
    pub commands: Vec<ZCodeSlashCommand>,
}

literal_tag!(
    /// `type: "mode_update"`.
    ZCodeModeUpdateType => "mode_update"
);

/// The agent pushes a mode change (such as switching from architect to code on its own).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModeUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeModeUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The current mode.
    pub current_mode_id: String,
    /// The available modes.
    pub available_modes: Vec<ZCodeTaskModeInfo>,
}

literal_tag!(
    /// `kind: "api_retry"`.
    ZCodeApiRetryKind => "api_retry"
);

/// The temporary state while the agent API hits a retryable error; in-memory UI only, never
/// persisted with the task. `attempt` is the retry in progress, from 1, not the total number of
/// attempts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeApiRetryStatus {
    /// Always `api_retry`.
    pub kind: ZCodeApiRetryKind,
    /// The retry in progress (from 1).
    pub attempt: u64,
    /// The maximum retries.
    pub max_retries: u64,
    /// The delay before the retry.
    #[serde(with = "js_number")]
    pub retry_delay_ms: f64,
    /// The HTTP status of the error.
    pub error_status: Option<i64>,
    /// The error text.
    pub error: String,
}

literal_tag!(
    /// `type: "session_info_update"`.
    ZCodeSessionInfoUpdateType => "session_info_update"
);

/// The agent pushes session meta information such as the title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionInfoUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeSessionInfoUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The title.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub title: Maybe<String>,
    /// An optional API retry status patch: absent means this update did not touch the field,
    /// `null` clears the retry state explicitly, an object enters / updates the retry.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api_retry: Maybe<ZCodeApiRetryStatus>,
    /// The /goal state patch zcode-cli projects through the compatible
    /// session_info_update._meta.zcode.target. Absent means no target change; `target: null`
    /// clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ZCodeTaskGoalChangedPatch>,
}

literal_tag!(
    /// `type: "goal_verification_update"`.
    ZCodeGoalVerificationUpdateType => "goal_verification_update"
);

/// A goal verification update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeGoalVerificationUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeGoalVerificationUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The verification.
    pub verification: ZCodeGoalVerification,
}

/// An accumulated cost.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeUsageCost {
    /// The amount.
    #[serde(with = "js_number")]
    pub amount: f64,
    /// The currency.
    pub currency: String,
}

literal_tag!(
    /// `type: "usage_update"`.
    ZCodeUsageUpdateType => "usage_update"
);

/// The agent pushes the realtime context window usage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeUsageUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeUsageUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The total context window size (tokens).
    pub size: u64,
    /// The tokens in use.
    pub used: u64,
    /// The accumulated cost.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub cost: Maybe<ZCodeUsageCost>,
    /// The cache hit information of the current main turn provider usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<ZCodeContextCacheUsage>,
    /// The context characters the agent estimates per source, for UI proportions, not a token
    /// ledger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<Vec<ZCodeContextUsageBreakdownItem>>,
}

literal_tag!(
    /// `type: "background_bash_jobs_update"`.
    ZCodeBackgroundTaskControlItemsUpdateType => "background_bash_jobs_update"
);

/// The background task controls the agent runtime reports; only the current host memory
/// state, never written to the session file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBackgroundTaskControlItemsUpdate {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeBackgroundTaskControlItemsUpdateType,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<InputId>,
    /// The jobs.
    pub jobs: Vec<ZCodeBackgroundTaskControlItem>,
}

literal_tag!(
    /// `type: "task_snapshot_updated"`.
    ZCodeTaskSnapshotUpdatedType => "task_snapshot_updated"
);

/// After residual data is flushed, tells the UI to fetch the snapshot again so late stream data
/// gets rendered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotUpdated {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskSnapshotUpdatedType,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<TaskRealtimeReason>,
    /// The event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    /// The run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// The stream watermark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_watermark: Option<TaskStreamWatermark>,
}

/// How a client consumes a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZCodeTaskClientMode {
    /// A continuously connected desktop.
    DesktopContinuous,
    /// A replayable web remote.
    WebRemoteReplayable,
}

/// The status of a runtime command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTaskRuntimeCommandStatus {
    /// Accepted.
    Accepted,
    /// Running.
    Running,
    /// Failed.
    Failed,
}

/// The base of a runtime command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskRuntimeCommandBase {
    /// The command.
    pub command_id: String,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The status.
    pub status: ZCodeTaskRuntimeCommandStatus,
    /// Created at.
    pub created_at: i64,
    /// Updated at.
    pub updated_at: i64,
    /// The client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The client label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_label: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

literal_tag!(
    /// `type: "send_prompt"`.
    ZCodeTaskSendPromptCommandType => "send_prompt"
);

/// A queued "send prompt" command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSendPromptCommand {
    /// The base fields.
    #[serde(flatten)]
    pub base: ZCodeTaskRuntimeCommandBase,
    /// The tag.
    #[serde(rename = "type")]
    pub type_: ZCodeTaskSendPromptCommandType,
    /// The content.
    pub content: String,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    /// A host command dispatched by a scheduled task keeps its automation context, so a drained
    /// queue does not expose CronCreate again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation_id: Option<String>,
}

/// A runtime command (only "send prompt" exists).
pub type ZCodeTaskRuntimeCommand = ZCodeTaskSendPromptCommand;

literal_tag!(
    /// `type: "task_stream_mirror_batch"`.
    TaskStreamMirrorBatchType => "task_stream_mirror_batch"
);

/// A batch of task stream mirror operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStreamMirrorBatch {
    /// The tag.
    #[serde(rename = "type")]
    pub type_: TaskStreamMirrorBatchType,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    pub task_id: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The run.
    pub run_id: String,
    /// The owning client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_client_id: Option<String>,
    /// The owning device label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_device_label: Option<String>,
    /// The batch sequence.
    pub batch_seq: u64,
    /// The first operation sequence.
    pub from_seq: u64,
    /// The last operation sequence.
    pub to_seq: u64,
    /// The operations.
    pub ops: Vec<TaskStreamMirrorOp>,
    /// Whether this is the last batch of the run.
    pub terminal: bool,
}

// ---- Persistence format ----

/// A session file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionFile {
    /// The task meta.
    pub meta: ZCodeTaskMeta,
    /// The messages.
    pub messages: Vec<ZCodePersistedMessage>,
    /// The file change records, stored per turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_changes: Option<Vec<ZCodePersistedFileChange>>,
    /// Git checkpoint metadata, stored per turn, only for undo orchestration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_checkpoints: Option<Vec<ZCodePersistedTurnCheckpoint>>,
}

/// The context usage carried by a runtime snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSessionContextUsageSnapshot {
    /// Tokens in use.
    pub used: u64,
    /// The window size.
    pub size: u64,
    /// The accumulated cost.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub cost: Maybe<ZCodeUsageCost>,
    /// The cache usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<ZCodeContextCacheUsage>,
    /// The per-source breakdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<Vec<ZCodeContextUsageBreakdownItem>>,
}

/// The non-persisted runtime state of a session.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionRuntimeSnapshot {
    /// The pending permission requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_permissions: Option<Vec<ZCodePermissionRequest>>,
    /// The pending elicitations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_elicitations: Option<Vec<ZCodeElicitationRequest>>,
    /// The active turn kind of the session; lets the UI tell ordinary streaming from compact
    /// maintenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_turn_kind: Option<ZCodeSessionActiveTurnKind>,
    /// Agent API network retries are a runtime hint, restored only with the snapshot, never
    /// written to the session JSON.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api_retry: Maybe<ZCodeApiRetryStatus>,
    /// The context window usage of the ZCode Protocol projection, restoring the context meter
    /// of the old task UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<ZCodeSessionContextUsageSnapshot>,
    /// The stream watermark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_watermark: Option<TaskStreamWatermark>,
    /// The pending runtime commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_commands: Option<Vec<ZCodeTaskRuntimeCommand>>,
    /// The restored state mapped from the persistent todos of the agent session store. The UI
    /// only uses it to restore the todo panel and never writes it back to the old session JSON.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub plan: Maybe<Vec<ZCodePlanStep>>,
    /// The runtime projection of the goal summary; computed on the fly from the agent DB /
    /// message tool parts, never written to the task index.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub goal_stats: Maybe<ZCodeTaskGoalStats>,
    /// The goal verifications.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub goal_verifications: Maybe<Vec<ZCodeGoalVerification>>,
    /// The goal verification timeline.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub goal_verification_timeline: Maybe<Vec<ZCodeGoalVerificationTimelineMeta>>,
    /// Grouped todos projected from the session's TodoWrite history; for display restore, not
    /// the authoritative todo store.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub todo_groups: Maybe<Vec<ZCodeTodoGroup>>,
    /// Compatibility field: host / runtime background task controls, restorable with the
    /// snapshot but never persisted to the session JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_bash_jobs: Option<Vec<ZCodeBackgroundTaskControlItem>>,
}

/// The history window metadata of a snapshot response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotHistory {
    /// Whether the response history window cut earlier messages; only returned by
    /// getTaskSnapshot, never written to the session JSON.
    pub truncated_before: bool,
    /// The total visible messages before cutting, so the UI can tell whether earlier history
    /// can still be fetched.
    pub total_messages: u64,
}

/// A task snapshot: a session file plus non-persisted response fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshot {
    /// The task meta.
    pub meta: ZCodeTaskMeta,
    /// The messages.
    pub messages: Vec<ZCodePersistedMessage>,
    /// The file change records, stored per turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_changes: Option<Vec<ZCodePersistedFileChange>>,
    /// Git checkpoint metadata, stored per turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_checkpoints: Option<Vec<ZCodePersistedTurnCheckpoint>>,
    /// The non-persisted runtime state, only assembled by getTaskSnapshot; never written to the
    /// session JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<ZCodeSessionRuntimeSnapshot>,
    /// The non-persisted history window metadata: whether this response is a tail window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<ZCodeTaskSnapshotHistory>,
    /// The visible commands returned by agent / app communication, restoring the `/` panel;
    /// never written to the session JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slash_commands: Option<Vec<ZCodeSlashCommand>>,
    /// The UI configuration projected from the session settings; only returned with the
    /// snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_options: Option<Vec<ZCodeConfigOption>>,
}

/// Whether a turn's file changes are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTurnFileState {
    /// Applied to the workspace.
    Applied,
    /// Reverted.
    Reverted,
}

/// The persisted file changes of one turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePersistedFileChange {
    /// The turn.
    pub turn_index: u64,
    /// The file snapshots.
    pub snapshots: Vec<ZCodePersistedFileSnapshot>,
    /// Whether this turn's file changes are still applied to the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_state: Option<ZCodeTurnFileState>,
}

/// The persisted file checkpoint metadata of one turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePersistedTurnCheckpoint {
    /// The turn.
    pub turn_index: u64,
    /// The file state checkpoint before the turn started.
    pub base_file_checkpoint_id: String,
    /// The file state checkpoint after the turn ended; may be empty while unfinished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_file_checkpoint_id: Option<String>,
}

/// A persisted file snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePersistedFileSnapshot {
    /// The path.
    pub path: String,
    /// The content before; null for a new file.
    pub before_content: Option<String>,
    /// The content after.
    pub after_content: String,
    /// How many times it was written.
    pub write_count: u64,
    /// Response snapshots only: the snapshot body was cut by the first-screen budget, and the
    /// full content can be fetched by ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_refs: Option<Vec<ZCodeTaskSnapshotFileContentRef>>,
}

/// One part of a persisted message, recording the interleaving of content / thought /
/// tool-call. History restore uses it to rebuild the UI parts array, so text does not pile up
/// on top with tool calls below.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum ZCodePersistedMessagePart {
    /// Content.
    #[serde(rename = "content")]
    Content {
        /// The text.
        content: String,
    },
    /// Thought.
    #[serde(rename = "thought")]
    Thought {
        /// The text.
        content: String,
    },
    /// A tool call.
    #[serde(rename = "tool-call")]
    ToolCall {
        /// The index into `tools`.
        tool_index: u64,
    },
}

/// The user's feedback on an assistant reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeAssistantMessageFeedback {
    /// Like.
    Like,
    /// Dislike.
    Dislike,
}

/// The checkpoint state of an assistant message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeAssistantCheckpointState {
    /// A partial checkpoint.
    Partial,
}

/// Why an assistant checkpoint was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeAssistantCheckpointReason {
    /// A tool completed.
    ToolCompleted,
    /// A part boundary.
    PartBoundary,
    /// Periodic.
    Periodic,
}

/// The role of a persisted message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodePersistedMessageRole {
    /// The user.
    User,
    /// The assistant.
    Assistant,
}

/// A persisted message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePersistedMessage {
    /// The original protocol messageId; keeps realtime messages and timeline dividers restored
    /// from a snapshot on the same identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The original messageIds kept after the projection merged assistants, so timeline anchors
    /// still hit merged sub-messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_message_ids: Option<Vec<String>>,
    /// The role.
    pub role: ZCodePersistedMessageRole,
    /// The content.
    pub content: String,
    /// The timestamp.
    pub timestamp: i64,
    /// The legacy goal display iteration of the assistant; only for the UI history status line,
    /// not used for verifier rounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<u64>,
    /// The model the message was sent with; old data falls back to task.meta.model on read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// A snapshot of the plain text character count; token estimates divide by one constant,
    /// so a later change of method can recompute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_count: Option<u64>,
    /// The final duration of the assistant in the history area; written only after the turn
    /// ends, so restoring history does not derive a wrong duration from timestamps.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// Whether the assistant ended by a user stop or an abnormal interruption; suppresses the
    /// promotion of the latest reply area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<bool>,
    /// The user's local feedback on the reply; only for ZCode display / statistics, never
    /// injected into the agent context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<ZCodeAssistantMessageFeedback>,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    /// The tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ZCodePersistedToolCall>>,
    /// The thought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
    /// The interleaving of the message parts, keeping content and tool calls in their original
    /// order on restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<ZCodePersistedMessagePart>>,
    /// The running snapshot of an assistant; restores to the latest parts boundary after a
    /// crash / restart, not a natural end of the turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_state: Option<ZCodeAssistantCheckpointState>,
    /// Why the checkpoint was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_reason: Option<ZCodeAssistantCheckpointReason>,
    /// When the checkpoint was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_updated_at: Option<i64>,
    /// The conversation turn of the message, linking per-turn file change summaries and
    /// rollback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_index: Option<u64>,
    /// Response snapshots only: large fields were cut by the first-screen budget, and the full
    /// body can be fetched by ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_refs: Option<Vec<ZCodeTaskSnapshotBodyRef>>,
    /// Response snapshots only: the slice when tools were cut by count, for fetching more tool
    /// calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_slice: Option<ZCodeTaskSnapshotToolSlice>,
    /// Synthetic divider metadata (context_compaction / session_fork), restored with the
    /// snapshot for the UI to render the divider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synthetic_timeline: Option<ZCodeTimelineMeta>,
}

/// A message body field cut in a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTaskSnapshotBodyField {
    /// `content`.
    Content,
    /// `thought`.
    Thought,
}

/// A reference to the full body of a cut message field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotBodyRef {
    /// The field.
    pub field: ZCodeTaskSnapshotBodyField,
    /// The reference.
    pub ref_id: String,
    /// The hash.
    pub hash: String,
    /// The full size in bytes.
    pub full_bytes: u64,
    /// The preview size in bytes.
    pub preview_bytes: u64,
}

/// A tool field cut in a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTaskSnapshotToolField {
    /// `input`.
    Input,
    /// `output`.
    Output,
    /// `raw`.
    Raw,
}

/// A file content field cut in a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZCodeTaskSnapshotFileContentField {
    /// `beforeContent`.
    BeforeContent,
    /// `afterContent`.
    AfterContent,
}

/// A reference to the full content of a cut tool field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotToolFieldRef {
    /// The field.
    pub field: ZCodeTaskSnapshotToolField,
    /// The reference.
    pub ref_id: String,
    /// The hash.
    pub hash: String,
    /// The full size in bytes.
    pub full_bytes: u64,
    /// The preview size in bytes.
    pub preview_bytes: u64,
}

/// A reference to the full content of a cut file snapshot field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotFileContentRef {
    /// The field.
    pub field: ZCodeTaskSnapshotFileContentField,
    /// The reference.
    pub ref_id: String,
    /// The hash.
    pub hash: String,
    /// The full size in bytes.
    pub full_bytes: u64,
    /// The preview size in bytes.
    pub preview_bytes: u64,
}

/// The slice of tools kept in a snapshot message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotToolSlice {
    /// The message index.
    pub persisted_message_index: u64,
    /// All tools of the message.
    pub total_tools: u64,
    /// The first kept tool.
    pub start_tool_index: u64,
    /// One past the last kept tool.
    pub end_tool_index_exclusive: u64,
}

/// The terminal status of a persisted tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodePersistedToolCallStatus {
    /// Completed.
    Completed,
    /// Failed.
    Failed,
    /// Denied.
    Denied,
    /// Stopped.
    Stopped,
}

/// A persisted tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePersistedToolCall {
    /// The fixed ZCode tool name; old snapshots may once have stored the title here, and
    /// readers must accept that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ZCodePersistedToolCallStatus>,
    /// The input.
    #[serde(default)]
    pub input: Value,
    /// The output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The raw payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
    /// Response snapshots only: large tool fields were cut by the first-screen budget, and the
    /// full content can be fetched by ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_refs: Option<Vec<ZCodeTaskSnapshotToolFieldRef>>,
}

/// Why a task realtime notification was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskRealtimeReason {
    /// A task was created.
    TaskCreated,
    /// A user message was saved.
    UserMessageSaved,
    /// An assistant message was saved.
    AssistantMessageSaved,
    /// The task status changed.
    TaskStatusChanged,
    /// The task meta changed.
    TaskMetaChanged,
    /// Pure configuration changes such as switching models used to be broadcast as
    /// task_meta_changed, and the UI could not tell "membership-related meta changes
    /// (rename / unread)" from "configuration changes unrelated to list membership", so every
    /// model switch triggered a global membership refetch plus a full table refresh. A reason of
    /// its own lets the policy layer degrade precisely.
    TaskModelChanged,
    /// Title updates (the first message writing the title / an automatic title after the turn)
    /// are likewise unrelated to membership and frequent; mixed into task_meta_changed they made
    /// every send / turn end trigger a global membership refetch.
    TaskTitleChanged,
    /// Pinned.
    TaskPinned,
    /// Unpinned.
    TaskUnpinned,
    /// Archived.
    TaskArchived,
    /// Unarchived.
    TaskUnarchived,
    /// Deleted.
    TaskDeleted,
    /// A gap in the stream mirror.
    StreamMirrorGap,
    /// The stream mirror owner was lost.
    StreamMirrorOwnerLost,
}

literal_tag!(
    /// `kind: "user_message"`.
    TaskStreamMirrorUserMessageKind => "user_message"
);

/// A mirrored user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStreamMirrorUserMessageOp {
    /// Always `user_message`.
    pub kind: TaskStreamMirrorUserMessageKind,
    /// The message.
    pub message_id: String,
    /// The content.
    pub content: String,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    /// The timestamp.
    pub timestamp: i64,
}

literal_tag!(
    /// `kind: "stream_event"`.
    TaskStreamMirrorStreamEventKind => "stream_event"
);

/// A mirrored stream event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskStreamMirrorStreamEventOp {
    /// Always `stream_event`.
    pub kind: TaskStreamMirrorStreamEventKind,
    /// The event.
    pub event: TaskStreamMirrorableEvent,
}

tagged_union! {
    /// The body of a mirror operation (the operation without its `seq`).
    pub enum TaskStreamMirrorOpBody("kind") {
        /// A user message.
        UserMessage(TaskStreamMirrorUserMessageOp) = "user_message",
        /// A stream event.
        StreamEvent(Box<TaskStreamMirrorStreamEventOp>) = "stream_event",
    }
}

/// One mirror operation with its sequence number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskStreamMirrorOp {
    /// The operation.
    #[serde(flatten)]
    pub op: TaskStreamMirrorOpBody,
    /// Its sequence number.
    pub seq: u64,
}

/// The stream watermark of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStreamWatermark {
    /// The run.
    pub run_id: String,
    /// The last operation sequence.
    pub op_seq: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn round_trip<T: serde::de::DeserializeOwned + Serialize>(sample: Value) -> T {
        let typed: T = serde_json::from_value(sample.clone()).expect("the sample deserializes");
        let back = serde_json::to_value(&typed).expect("the value serializes");
        assert_eq!(
            zc_json::stringify::to_string(&back),
            zc_json::stringify::to_string(&sample)
        );
        typed
    }

    #[test]
    fn stream_events_dispatch_on_their_type() {
        let chunk = json!({
            "type": "agent_message_chunk", "taskId": "t", "traceId": "tr", "inputId": "i",
            "parentToolUseId": null, "content": "hi"
        });
        let event: ZCodeStreamEvent = round_trip(chunk);
        let ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::AgentMessageChunk(chunk)) =
            event
        else {
            panic!("an agent message chunk is a mirrorable event");
        };
        assert_eq!(chunk.parent_tool_use_id, Maybe::Null);
        let steer = json!({
            "type": "turn_steer_status", "taskId": "t", "traceId": "tr", "status": "drained"
        });
        assert!(matches!(
            round_trip::<ZCodeStreamEvent>(steer),
            ZCodeStreamEvent::TurnSteerStatus(_)
        ));
        let unknown = json!({"type": "nope", "taskId": "t"});
        assert!(serde_json::from_value::<ZCodeStreamEvent>(unknown).is_err());
    }

    #[test]
    fn a_standalone_struct_keeps_its_tag() {
        let request = json!({
            "type": "permission_request", "taskId": "t", "traceId": "tr", "requestId": "r",
            "description": "d", "kind": "edit", "options": [], "raw": {"x": 1}
        });
        let typed: ZCodePermissionRequest = round_trip(request);
        assert_eq!(typed.type_, ZCodePermissionRequestType::Value);
        let wrong = json!({
            "type": "tool_call", "taskId": "t", "traceId": "tr", "requestId": "r",
            "description": "d", "kind": "edit", "options": [], "raw": null
        });
        assert!(serde_json::from_value::<ZCodePermissionRequest>(wrong).is_err());
    }

    #[test]
    fn attachments_and_parts_round_trip() {
        let message = json!({
            "role": "user", "content": "c", "timestamp": 1, "durationMs": 1.5,
            "attachments": [{"kind": "file", "filename": "a", "mimeType": "text/plain", "sizeBytes": 3, "sourceKind": "clipboard-text"}],
            "parts": [{"type": "content", "content": "c"}, {"type": "tool-call", "toolIndex": 0}]
        });
        let typed: ZCodePersistedMessage = round_trip(message);
        assert!(matches!(
            typed.attachments.as_deref(),
            Some([ZCodePromptAttachment::File(_)])
        ));
        let integral =
            json!({"role": "assistant", "content": "", "timestamp": 2, "durationMs": 14});
        let typed: ZCodePersistedMessage = round_trip(integral);
        assert_eq!(typed.duration_ms, Some(14.0));
    }

    #[test]
    fn mirror_ops_flatten_their_body_next_to_seq() {
        let batch = json!({
            "type": "task_stream_mirror_batch", "workspacePath": "/w", "workspaceKey": "k",
            "taskId": "t", "traceId": "tr", "runId": "r", "batchSeq": 1, "fromSeq": 1, "toSeq": 2,
            "ops": [
                {"kind": "user_message", "messageId": "m", "content": "c", "timestamp": 5, "seq": 1},
                {"kind": "stream_event", "event": {"type": "plan", "taskId": "t", "traceId": "tr", "steps": [{"id": "s", "title": "x", "status": "in_progress"}]}, "seq": 2}
            ],
            "terminal": false
        });
        let typed: ZCodeStreamEvent = round_trip(batch);
        let ZCodeStreamEvent::TaskStreamMirrorBatch(batch) = typed else {
            panic!("a mirror batch event");
        };
        assert_eq!(batch.ops[1].seq, 2);
        assert!(matches!(
            batch.ops[1].op,
            TaskStreamMirrorOpBody::StreamEvent(_)
        ));
    }

    #[test]
    fn auto_resolution_and_attribution_shapes() {
        let snoozed = json!({"state": "snoozed", "startedAt": 1, "snoozedAt": 2});
        assert!(matches!(
            round_trip::<ZCodeTaskInteractionAutoResolution>(snoozed),
            ZCodeTaskInteractionAutoResolution::Snoozed { .. }
        ));
        let off_peak = json!({"offPeakTaskId": "o", "offPeakRunType": "init"});
        assert!(matches!(
            round_trip::<ZCodeBackgroundTurnAttribution>(off_peak),
            ZCodeBackgroundTurnAttribution::OffPeak { .. }
        ));
        assert!(matches!(
            round_trip::<ZCodeBackgroundTurnAttribution>(json!({})),
            ZCodeBackgroundTurnAttribution::None {}
        ));
    }

    #[test]
    fn the_glm_model_state_update_flattens_its_payload() {
        let update = json!({
            "type": "glm_agent_model_state_update", "taskId": "t", "traceId": "tr",
            "version": 1, "sessionId": "s", "reason": "model_changed",
            "model": {"currentValue": "glm"},
            "thoughtLevel": {"enabled": true, "options": [{"value": "high", "name": "High"}]},
            "contextWindow": {"tokens": 200000}
        });
        let typed: ZCodeStreamEvent = round_trip(update);
        assert!(matches!(
            typed,
            ZCodeStreamEvent::GlmAgentModelStateUpdate(_)
        ));
    }

    #[test]
    fn goals_keep_null_and_absent_apart() {
        let goal = json!({
            "sessionID": "s", "targetID": "t", "objective": "o", "summaryTitle": null,
            "status": "budget_limited", "tokenBudget": null, "tokensUsed": 3,
            "timeUsedSeconds": 2.5, "activeInputId": null, "time": {"created": 1, "updated": 2}
        });
        let typed: ZCodeTaskGoal = round_trip(goal);
        assert_eq!(typed.active_input_id, Maybe::Null);
        assert_eq!(typed.active_run_started_at_ms, Maybe::Absent);
    }
}
