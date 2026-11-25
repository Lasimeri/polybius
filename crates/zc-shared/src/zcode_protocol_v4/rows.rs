//! Port of `packages/shared/src/zcode-protocol-v4/rows.ts`: the `ConversationRow` types.
//!
//! Rows are self-contained. Three structural rules: a row is self-contained (rendering any row
//! never needs another row); a structural change replaces the whole row (`row.upserted`) and
//! text growth appends (`row.delta`); a turn is a label on a row, not a container.
//!
//! Differences from the TypeScript:
//! - The spread `rowBaseFields` is [`row_base_fields`] for the schemas and the flattened
//!   [`RowBase`] struct for the types; each row struct carries its literal `kind` as a
//!   one-variant enum and [`ConversationRow`] dispatches on `kind`.
//! - `.optional().catch(undefined)` is `.optional().catch_(null)` (a `zc_schema` catch value is a
//!   JSON value); the typed row reads the `null` as an absent field.
//! - The two `modelChange` members of the marker union are one variant whose `from*` fields are
//!   optional (the schema still requires both or neither).
//! - Inline `z.enum` fields get named enums.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::schema::{
    Schema, array, boolean, enum_, literal, never, number, object, string, union, unknown,
};

use crate::bots::{BotGroupInputSource, bot_group_input_source_schema};
use crate::conversation_selection::{ConversationSelectionText, conversation_quotes_schema};
use crate::execution_output_preview::{ExecutionOutputPreview, execution_output_preview_schema};
use crate::highspeed::{HighspeedMessageMeta, highspeed_message_meta_schema};
use crate::zcode_protocol_v4::attachment_ref::{AttachmentRef, attachment_ref_schema};
use crate::zcode_protocol_v4::core::timestamp_schema;
use crate::zcode_protocol_v4::input_intent::{
    ConversationInputSource, conversation_input_source_schema,
};
use crate::zcode_protocol_v4::tool_display::{
    ToolCallDisplay, ToolOutput, ToolProgress, tool_call_display_schema, tool_output_schema,
    tool_progress_schema,
};
use crate::zcode_task_types_core::{
    ZCodeAssistantMessageFeedback, ZCodeInputOrigin, js_number_opt, literal_tag, tagged_union,
};

// The row-level metadata of workflow turns was split into workflow-row-meta.ts (max-lines); the
// names are re-exported here unchanged.
pub use crate::zcode_protocol_v4::workflow_row_meta::{
    BackgroundResultOriginMeta, WorkflowBlockedMeta, WorkflowLaunchMeta, WorkflowNotificationMeta,
    WorkflowSettingsAmendMeta, background_result_origin_meta_schema, workflow_blocked_meta_schema,
    workflow_launch_meta_schema, workflow_notification_meta_schema,
    workflow_settings_amend_meta_schema,
};

/// The row base fields (`rowBaseFields`). rowId: monotonic within a session, never reused, a
/// deterministic pure function of the event log.
pub fn row_base_fields() -> [(&'static str, Schema); 8] {
    [
        ("rowId", number()),
        ("turnId", string()),
        // Canonical identity: a new CLI sends it on every row; optional only for old frames.
        // entityId locates the persistent entity, productTurnId is the product turn; the UI must
        // not guess them.
        ("entityId", string().min(1).optional()),
        ("productTurnId", string().min(1).optional()),
        ("visibility", literal("visible").optional()),
        ("createdAt", timestamp_schema()),
        ("createdAtSeq", number()),
        // All false by default; only keys that are true are sent. canRewind is not in the
        // payload (rewind is the UI entry of editUserQuery).
        ("actions", row_actions_schema()),
    ]
}

/// The actions of a row (`rowActionsSchema`, optional).
pub fn row_actions_schema() -> Schema {
    object([
        ("canFork", literal(true).optional()),
        ("canEdit", literal(true).optional()),
        ("canRetry", literal(true).optional()),
        ("canRewindFiles", literal(true).optional()),
        ("editDisposition", enum_(&["rewind", "fork"]).optional()),
    ])
    .optional()
}

/// What editing a user row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowEditDisposition {
    /// Rewind in place.
    Rewind,
    /// Fork.
    Fork,
}

/// The actions of a row (`NonNullable<z.infer<typeof rowActionsSchema>>`); each flag is only
/// `true` on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowActions {
    /// Can fork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_fork: Option<bool>,
    /// Can edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_edit: Option<bool>,
    /// Can retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_retry: Option<bool>,
    /// Can rewind files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_rewind_files: Option<bool>,
    /// What editing does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_disposition: Option<RowEditDisposition>,
}

literal_tag!(
    /// `visibility: "visible"`.
    RowVisibility => "visible"
);

/// The fields every row starts with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowBase {
    /// The row id.
    pub row_id: u64,
    /// The turn.
    pub turn_id: String,
    /// The persistent entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    /// The product turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_turn_id: Option<String>,
    /// Always `visible` when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<RowVisibility>,
    /// Created at.
    pub created_at: i64,
    /// The sequence at creation.
    pub created_at_seq: u64,
    /// The actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<RowActions>,
}

fn row_object<const N: usize>(fields: [(&'static str, Schema); N]) -> Schema {
    object(row_base_fields().into_iter().chain(fields))
}

/// One visual work segment of a turn (`turnWorkSegmentSchema`).
pub fn turn_work_segment_schema() -> Schema {
    object([
        ("segmentId", string().min(1)),
        ("triggerEntityId", string().min(1).optional()),
        ("startedAt", timestamp_schema()),
        ("endedAt", timestamp_schema().optional()),
        ("activeMs", number().nonnegative().optional()),
    ])
}

/// The type inferred from [`turn_work_segment_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnWorkSegment {
    /// The segment.
    pub segment_id: String,
    /// The entity that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_entity_id: Option<String>,
    /// Started at.
    pub started_at: i64,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// Active time.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub active_ms: Option<f64>,
}

/// The turn header row (`turnHeaderRowSchema`): the product turn boundary, the authoritative
/// working time and the per-turn file summary. Internal fold boundaries produced by guides are
/// expressed by workSegments; row ownership is still decided by the CLI, the client has zero
/// ownership logic.
pub fn turn_header_row_schema() -> Schema {
    row_object([
        ("kind", literal("turnHeader")),
        // workflowLaunch: a controlOnly turn started directly from the hub. Documented skew: a
        // value added to a closed enum makes an old desktop with a new CLI fail to parse the row
        // and drop it (the same class as backgroundSource: "workflow" below), accepted while CLI
        // and desktop ship together.
        (
            "origin",
            enum_(&[
                "userInput",
                "backgroundResult",
                "goalContinuation",
                "editRerun",
                "workflowLaunch",
            ]),
        ),
        // The execution semantics are decided by the CLI projection; the UI must not infer them
        // from the input text or the duration. Optional only for old snapshots.
        ("executionKind", enum_(&["agent", "controlOnly"]).optional()),
        // The command attribution of the current query and the historical round count.
        ("sourceCommandId", string().optional()),
        ("historyRoundCount", number().int().nonnegative().optional()),
        (
            "state",
            enum_(&[
                "running",
                "completedSuccess",
                "completedInterrupted",
                "failed",
            ]),
        ),
        ("startedAt", timestamp_schema()),
        ("endedAt", timestamp_schema().optional()),
        // The authoritative working time: excludes permission waits / user input waits /
        // verifier waits.
        ("activeMs", number().optional()),
        // The accumulated output usage of main-chain ModelComplete within the current product
        // turn.
        ("outputTokens", number().int().nonnegative().optional()),
        // Real durations the CLI aggregates from runtime events.
        ("modelDurationMs", number().nonnegative().optional()),
        ("toolDurationMs", number().nonnegative().optional()),
        ("otherDurationMs", number().nonnegative().optional()),
        // A guide does not cut the product turn, but each accepted guide opens its own visual
        // work segment. Absent on ordinary turns for old snapshot compatibility; once a guide
        // appears the CLI projects the first and all later segments.
        ("workSegments", array(turn_work_segment_schema()).optional()),
        (
            "originMeta",
            background_result_origin_meta_schema().optional(),
        ),
        // Present on turns with origin === "workflowLaunch" (the live projection source);
        // beside originMeta, not reusing its shape.
        ("workflowLaunch", workflow_launch_meta_schema().optional()),
        (
            "fileChanges",
            object([
                ("additions", number()),
                ("deletions", number()),
                ("files", number()),
                ("state", enum_(&["active", "reverted"]).optional()),
            ])
            .optional(),
        ),
    ])
}

literal_tag!(
    /// `kind: "turnHeader"`.
    TurnHeaderRowKind => "turnHeader"
);

/// The origin of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnHeaderOrigin {
    /// User input.
    UserInput,
    /// A background result.
    BackgroundResult,
    /// A goal continuation.
    GoalContinuation,
    /// An edit rerun.
    EditRerun,
    /// A workflow launch.
    WorkflowLaunch,
}

/// The execution kind of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnExecutionKind {
    /// The agent ran.
    Agent,
    /// Control only.
    ControlOnly,
}

/// The state of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnHeaderState {
    /// Running.
    Running,
    /// Completed successfully.
    CompletedSuccess,
    /// Completed by interruption.
    CompletedInterrupted,
    /// Failed.
    Failed,
}

/// Whether a turn's file changes are active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TurnFileChangesState {
    /// Active.
    Active,
    /// Reverted.
    Reverted,
}

/// The file summary of a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnFileChanges {
    /// Lines added.
    pub additions: u64,
    /// Lines deleted.
    pub deletions: u64,
    /// Files.
    pub files: u64,
    /// The state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<TurnFileChangesState>,
}

/// The type inferred from [`turn_header_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnHeaderRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `turnHeader`.
    pub kind: TurnHeaderRowKind,
    /// The origin.
    pub origin: TurnHeaderOrigin,
    /// The execution kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_kind: Option<TurnExecutionKind>,
    /// The source command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    /// The historical round count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_round_count: Option<u64>,
    /// The state.
    pub state: TurnHeaderState,
    /// Started at.
    pub started_at: i64,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// The authoritative working time.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub active_ms: Option<f64>,
    /// Output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    /// Model time.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub model_duration_ms: Option<f64>,
    /// Tool time.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub tool_duration_ms: Option<f64>,
    /// Other time.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub other_duration_ms: Option<f64>,
    /// The work segments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_segments: Option<Vec<TurnWorkSegment>>,
    /// The background result origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// The workflow launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_launch: Option<WorkflowLaunchMeta>,
    /// The file summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_changes: Option<TurnFileChanges>,
}

/// The user input row (`userInputRowSchema`); originMeta eliminates text sniffing.
pub fn user_input_row_schema() -> Schema {
    row_object([
        ("kind", literal("userInput")),
        ("inputOrigin", enum_(&["desktop", "mobile"]).optional()),
        ("botGroupSource", bot_group_input_source_schema().optional()),
        (
            "conversationQuotes",
            conversation_quotes_schema().optional(),
        ),
        ("text", string()),
        // text from this index on is engine-appended text (dwf ask footnote / nudge), which
        // the GUI folds into a collapsed disclosure; 0 = all of it; absent = none.
        ("epilogueStart", number().int().nonnegative().optional()),
        // workflowLaunch: the user-visible row of a turn started directly from the hub. The
        // message text still goes into text (the degraded rendering of old clients / the TUI is
        // that canonical English sentence); new clients draw the run card at the turn tail from
        // the workflowLaunch metadata below instead of a bubble.
        (
            "origin",
            enum_(&[
                "realUser",
                "backgroundResult",
                "goalContinuation",
                "mailbox",
                "synthetic",
                "workflowLaunch",
            ]),
        ),
        (
            "originMeta",
            object([
                // The same values as backgroundResultOriginMetaSchema (including the workflow
                // run's "workflow").
                (
                    "backgroundSource",
                    enum_(&["bash", "subagent", "workflow"]).optional(),
                ),
                ("workId", string().optional()),
                ("senderSessionId", string().optional()),
                ("senderLabel", string().optional()),
            ])
            .optional(),
        ),
        // Present on rows with origin === "workflowLaunch"; the same as on the turnHeader.
        ("workflowLaunch", workflow_launch_meta_schema().optional()),
        // Injected through turn-steer (guideModeTurnSteer).
        ("guided", literal(true).optional()),
        // Required for realUser / guided; absent for system sources. The overlay anchor.
        ("sourceCommandId", string().optional()),
        // edit / retry mint a new sourceCommandId; this field always points at the canonical
        // input root, for lineage decisions across reruns such as one-off recovery budgets.
        ("rootSourceCommandId", string().optional()),
        // The submitter identity written by CLI admission.
        ("clientId", string().optional()),
        // The persistent fact for accelerated history display.
        ("highspeed", highspeed_message_meta_schema().optional()),
        // A duplicated definition once stripped the source during row validation after
        // dequeue, losing the preview entry of historical attachments; it shares the schema of
        // inbound references.
        ("attachments", array(attachment_ref_schema()).optional()),
        // Messages sent by a plugin UI carry the source; the card shows "from plugin X".
        ("source", conversation_input_source_schema().optional()),
    ])
}

literal_tag!(
    /// `kind: "userInput"`.
    UserInputRowKind => "userInput"
);

/// The origin of a user input row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UserInputOrigin {
    /// A real user.
    RealUser,
    /// A background result.
    BackgroundResult,
    /// A goal continuation.
    GoalContinuation,
    /// A mailbox message.
    Mailbox,
    /// Synthetic.
    Synthetic,
    /// A workflow launch.
    WorkflowLaunch,
}

/// The background source of a user input row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserInputBackgroundSource {
    /// A background shell.
    Bash,
    /// A subagent.
    Subagent,
    /// A workflow run.
    Workflow,
}

/// The origin meta of a user input row.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInputOriginMeta {
    /// The background source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_source: Option<UserInputBackgroundSource>,
    /// The work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_id: Option<String>,
    /// The sending session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_session_id: Option<String>,
    /// The sender label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_label: Option<String>,
}

/// The type inferred from [`user_input_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInputRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `userInput`.
    pub kind: UserInputRowKind,
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_origin: Option<ZCodeInputOrigin>,
    /// The bot group source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_group_source: Option<BotGroupInputSource>,
    /// The quoted conversation selections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_quotes: Option<Vec<ConversationSelectionText>>,
    /// The text.
    pub text: String,
    /// Where engine-appended text starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epilogue_start: Option<u64>,
    /// The origin.
    pub origin: UserInputOrigin,
    /// The origin meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_meta: Option<UserInputOriginMeta>,
    /// The workflow launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_launch: Option<WorkflowLaunchMeta>,
    /// Injected through turn-steer (only `true` on the wire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guided: Option<bool>,
    /// The source command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    /// The canonical input root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_source_command_id: Option<String>,
    /// The submitting client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The highspeed meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed: Option<HighspeedMessageMeta>,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AttachmentRef>>,
    /// The structured source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ConversationInputSource>,
}

/// The assistant text row (`assistantTextRowSchema`). Invariant: appends only go into rows with
/// state="streaming"; an ordinary new response always gets a new rowId. The only exception is
/// an output-token Continue that ProductProjection confirmed from length / zero-tool facts,
/// which reopens the visually adjacent assistantText row of the same turn; the client still
/// only observes standard row.upserted + row.delta.
pub fn assistant_text_row_schema() -> Schema {
    row_object([
        ("kind", literal("assistantText")),
        // The body and tools of one model response share this id.
        ("assistantResponseId", string().min(1).optional()),
        ("text", string()),
        (
            "state",
            enum_(&["streaming", "complete", "interrupted", "failed"]),
        ),
        ("model", string().optional()),
        ("feedback", enum_(&["like", "dislike"]).optional()),
    ])
}

literal_tag!(
    /// `kind: "assistantText"`.
    AssistantTextRowKind => "assistantText"
);

/// The state of an assistant text row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssistantTextState {
    /// Streaming.
    Streaming,
    /// Complete.
    Complete,
    /// Interrupted.
    Interrupted,
    /// Failed.
    Failed,
}

/// The type inferred from [`assistant_text_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantTextRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `assistantText`.
    pub kind: AssistantTextRowKind,
    /// The model response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_response_id: Option<String>,
    /// The text.
    pub text: String,
    /// The state.
    pub state: AssistantTextState,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The feedback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<ZCodeAssistantMessageFeedback>,
}

/// The reasoning row (`reasoningRowSchema`).
pub fn reasoning_row_schema() -> Schema {
    row_object([
        ("kind", literal("reasoning")),
        // The thinking, body and tools of one model response share this id.
        ("assistantResponseId", string().min(1).optional()),
        ("text", string()),
        ("state", enum_(&["streaming", "complete", "interrupted"])),
        ("durationMs", number().optional()),
    ])
}

literal_tag!(
    /// `kind: "reasoning"`.
    ReasoningRowKind => "reasoning"
);

/// The state of a reasoning row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningState {
    /// Streaming.
    Streaming,
    /// Complete.
    Complete,
    /// Interrupted.
    Interrupted,
}

/// The type inferred from [`reasoning_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `reasoning`.
    pub kind: ReasoningRowKind,
    /// The model response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_response_id: Option<String>,
    /// The text.
    pub text: String,
    /// The state.
    pub state: ReasoningState,
    /// The thinking duration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
}

/// The app a Computer Use tool call acted on (`cuaAppIdentitySchema`).
pub fn cua_app_identity_schema() -> Schema {
    object([
        ("pid", number().int().positive()),
        ("name", string().trim().min(1).max(256)),
        ("bundleId", string().trim().min(1).max(512).optional()),
    ])
    .strict()
}

/// The type inferred from [`cua_app_identity_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaAppIdentity {
    /// The process id.
    pub pid: u64,
    /// The app name.
    pub name: String,
    /// The bundle id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
}

/// The tool call row (`toolCallRowSchema`). The display schemas live in tool_display.rs.
pub fn tool_call_row_schema() -> Schema {
    row_object([
        ("kind", literal("toolCall")),
        // The body and tools of one model response share this id.
        ("assistantResponseId", string().min(1).optional()),
        ("toolCallId", string()),
        ("toolName", string()),
        (
            "status",
            enum_(&[
                "inputStreaming",
                "pendingApproval",
                "running",
                "success",
                "error",
                "cancelled",
            ]),
        ),
        ("inputText", string()),
        ("input", unknown().optional()),
        ("cuaApp", cua_app_identity_schema().optional()),
        ("output", tool_output_schema().optional()),
        // A display that fails to parse only drops this card's payload, never the whole row
        // (decorative payloads must not decide the life of a row / frame / subscription).
        (
            "display",
            tool_call_display_schema().optional().catch_(Value::Null),
        ),
        // Required when status=error.
        (
            "error",
            object([("code", string()), ("message", string())]).optional(),
        ),
        // Appears while running (ToolCallProgress events), cleared at the terminal state.
        ("progress", tool_progress_schema().optional()),
        // The bounded Bash content shared by continuous / replayable, cleared at the terminal
        // state or on handover to the background.
        (
            "outputPreview",
            execution_output_preview_schema().optional(),
        ),
        // Points at the pendingInteractions item when status=pendingApproval.
        ("approvalInteractionId", string().optional()),
        ("backgrounded", literal(true).optional()),
        ("workId", string().optional()),
        ("startedAt", timestamp_schema().optional()),
        ("endedAt", timestamp_schema().optional()),
    ])
}

literal_tag!(
    /// `kind: "toolCall"`.
    ToolCallRowKind => "toolCall"
);

/// The status of a tool call row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolCallRowStatus {
    /// The input is streaming.
    InputStreaming,
    /// Waiting for approval.
    PendingApproval,
    /// Running.
    Running,
    /// Succeeded.
    Success,
    /// Failed.
    Error,
    /// Cancelled.
    Cancelled,
}

/// The error of a tool call row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallRowError {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
}

/// The type inferred from [`tool_call_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `toolCall`.
    pub kind: ToolCallRowKind,
    /// The model response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_response_id: Option<String>,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The status.
    pub status: ToolCallRowStatus,
    /// The raw input text.
    pub input_text: String,
    /// The parsed input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// The Computer Use app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cua_app: Option<CuaAppIdentity>,
    /// The output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<ToolOutput>,
    /// The display projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolCallDisplay>,
    /// The error (status=error).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ToolCallRowError>,
    /// The progress while running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<ToolProgress>,
    /// The bounded Bash output preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_preview: Option<ExecutionOutputPreview>,
    /// The pending interaction when status=pendingApproval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_interaction_id: Option<String>,
    /// Moved to the background (only `true` on the wire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backgrounded: Option<bool>,
    /// The background work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_id: Option<String>,
    /// Started at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
}

/// The type of a conversation artifact (`conversationArtifactTypeSchema`). Shared result
/// artifacts are part of the formal session projection; in the local projection `ref` is a
/// host-authorized read reference, and the public share projection must replace it with
/// zcode-artifact://share/:id and never pass local paths through.
pub fn conversation_artifact_type_schema() -> Schema {
    enum_(&["pdf", "pptx", "docx", "xlsx", "image", "html", "md", "text"])
}

/// The type inferred from [`conversation_artifact_type_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConversationArtifactType {
    /// PDF.
    Pdf,
    /// PowerPoint.
    Pptx,
    /// Word.
    Docx,
    /// Excel.
    Xlsx,
    /// An image.
    Image,
    /// HTML.
    Html,
    /// Markdown.
    Md,
    /// Plain text.
    Text,
}

/// The artifact row (`artifactRowSchema`).
pub fn artifact_row_schema() -> Schema {
    row_object([
        ("kind", literal("artifact")),
        ("artifactVersionId", string().trim().min(1)),
        ("logicalArtifactKey", string().trim().min(1)),
        ("displayName", string().trim().min(1)),
        ("artifactType", conversation_artifact_type_schema()),
        ("mimeType", string().trim().min(1)),
        ("sizeBytes", number().int().nonnegative()),
        (
            "sha256",
            string().regex(
                JsRegex::new("^[0-9a-f]{64}$", "u").expect("the constant sha256 pattern compiles"),
            ),
        ),
        ("ref", string().trim().min(1)),
        ("state", literal("current")),
    ])
}

literal_tag!(
    /// `kind: "artifact"`.
    ArtifactRowKind => "artifact"
);
literal_tag!(
    /// `state: "current"`.
    ArtifactRowState => "current"
);

/// The type inferred from [`artifact_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `artifact`.
    pub kind: ArtifactRowKind,
    /// The artifact version.
    pub artifact_version_id: String,
    /// The logical artifact key.
    pub logical_artifact_key: String,
    /// The display name.
    pub display_name: String,
    /// The artifact type.
    pub artifact_type: ConversationArtifactType,
    /// The MIME type.
    pub mime_type: String,
    /// The size.
    pub size_bytes: u64,
    /// The SHA-256 (lowercase hex).
    pub sha256: String,
    /// The read reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// Always `current`.
    pub state: ArtifactRowState,
}

/// The subagent row (`subagentRowSchema`). Precondition: subagent mirror events must enter the
/// event log.
pub fn subagent_row_schema() -> Schema {
    row_object([
        ("kind", literal("subagent")),
        // The Agent/Task tool call that started this subagent; the order of concurrent spawns
        // cannot serve as the link.
        ("parentToolCallId", string().optional()),
        ("subagentType", string()),
        (
            "status",
            enum_(&["running", "success", "failed", "cancelled"]),
        ),
        ("summaryText", string()),
        // Present -> the UI may drill down by subscribing to conversation/<childSessionId>
        // (child rows are not embedded).
        ("childSessionId", string().optional()),
        ("backgrounded", literal(true).optional()),
        ("workId", string().optional()),
        ("startedAt", timestamp_schema().optional()),
        ("endedAt", timestamp_schema().optional()),
    ])
}

literal_tag!(
    /// `kind: "subagent"`.
    SubagentRowKind => "subagent"
);

/// The status of a subagent row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubagentRowStatus {
    /// Running.
    Running,
    /// Succeeded.
    Success,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

/// The type inferred from [`subagent_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `subagent`.
    pub kind: SubagentRowKind,
    /// The starting tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// The subagent type.
    pub subagent_type: String,
    /// The status.
    pub status: SubagentRowStatus,
    /// The summary text.
    pub summary_text: String,
    /// The child session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<String>,
    /// Moved to the background (only `true` on the wire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backgrounded: Option<bool>,
    /// The background work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_id: Option<String>,
    /// Started at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
}

/// The hook runtime descriptor (`hookExecutionDescriptorSchema`), only for compatibility of CLI
/// event / projection input. Conversation wire rows use the client-safe summary below and never
/// carry commands, absolute paths, stdin / stdout / stderr / tool input or environment
/// variables.
pub fn hook_execution_descriptor_schema() -> Schema {
    object([
        ("clientVisible", literal(true)),
        (
            "sourceKind",
            enum_(&["user", "plugin", "project", "internal"]),
        ),
        ("sourcePath", string().optional()),
        ("pluginId", string().optional()),
        ("pluginName", string().optional()),
        ("statusMessage", string().optional()),
        ("executionType", enum_(&["process", "command"])),
        ("executionMode", enum_(&["foreground", "background"])),
        ("commandDisplay", string()),
        ("timeoutMs", number().int().positive()),
    ])
    .strict()
}

/// Where a hook comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookDescriptorSourceKind {
    /// User settings.
    User,
    /// A plugin.
    Plugin,
    /// The project.
    Project,
    /// Internal.
    Internal,
}

/// How a hook executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookExecutionType {
    /// A process.
    Process,
    /// A command.
    Command,
}

/// Whether a hook runs in the foreground.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookExecutionMode {
    /// Foreground.
    Foreground,
    /// Background.
    Background,
}

/// The type inferred from [`hook_execution_descriptor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookExecutionDescriptor {
    /// Always `true`.
    pub client_visible: bool,
    /// The source.
    pub source_kind: HookDescriptorSourceKind,
    /// The source path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The plugin name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The execution type.
    pub execution_type: HookExecutionType,
    /// The execution mode.
    pub execution_mode: HookExecutionMode,
    /// The command as displayed.
    pub command_display: String,
    /// The timeout.
    pub timeout_ms: u64,
}

/// The client-safe projection of one hook execution (`hookExecutionProjectionSchema`).
pub fn hook_execution_projection_schema() -> Schema {
    object([
        ("hookRunId", string().min(1)),
        ("hookIndex", number().int().nonnegative()),
        // True only when HookRunStarted was observed for the same runId; false for an
        // admission-only block.
        ("didExecute", boolean()),
        ("state", enum_(&["running", "completed", "failed"])),
        (
            "outcome",
            enum_(&["success", "blocked", "failed", "cancelled", "timed_out"]).optional(),
        ),
        ("blockReason", string().trim().min(1).optional()),
        ("startedAt", timestamp_schema()),
        ("endedAt", timestamp_schema().optional()),
        ("durationMs", number().nonnegative().optional()),
        ("displayName", string().trim().min(1)),
        ("sourceKind", enum_(&["user", "plugin", "project"])),
        ("pluginName", string().optional()),
        ("toolName", string().optional()),
    ])
    .strict()
}

/// The state of a hook execution or invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookRunState {
    /// Running.
    Running,
    /// Completed.
    Completed,
    /// Failed.
    Failed,
}

/// The outcome of a hook execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookExecutionOutcome {
    /// Succeeded.
    Success,
    /// Blocked.
    Blocked,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
    /// Timed out.
    TimedOut,
}

/// The client-visible source of a hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookProjectionSourceKind {
    /// User settings.
    User,
    /// A plugin.
    Plugin,
    /// The project.
    Project,
}

/// The type inferred from [`hook_execution_projection_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookExecutionProjection {
    /// The run.
    pub hook_run_id: String,
    /// The index.
    pub hook_index: u64,
    /// Whether it executed.
    pub did_execute: bool,
    /// The state.
    pub state: HookRunState,
    /// The outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<HookExecutionOutcome>,
    /// Why it blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_reason: Option<String>,
    /// Started at.
    pub started_at: i64,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// The duration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// The display name.
    pub display_name: String,
    /// The source.
    pub source_kind: HookProjectionSourceKind,
    /// The plugin name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The tool name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

/// The hook invocation row (`hookInvocationRowSchema`).
pub fn hook_invocation_row_schema() -> Schema {
    row_object([
        ("kind", literal("hookInvocation")),
        ("hookInvocationId", string().min(1)),
        (
            "hookEventName",
            enum_(&[
                "SessionStart",
                "UserPromptSubmit",
                "PreToolUse",
                "PermissionRequest",
                "PostToolUse",
                "PostToolUseFailure",
                "Stop",
            ]),
        ),
        ("hookCount", number().int().positive()),
        ("state", enum_(&["running", "completed", "failed"])),
        ("startedAt", timestamp_schema()),
        ("endedAt", timestamp_schema().optional()),
        ("durationMs", number().nonnegative().optional()),
        ("lane", enum_(&["assistantWork", "toolBefore", "toolAfter"])),
        ("anchorToolCallId", string().optional()),
        ("executions", array(hook_execution_projection_schema())),
    ])
}

literal_tag!(
    /// `kind: "hookInvocation"`.
    HookInvocationRowKind => "hookInvocation"
);

/// The hook event of an invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookEventName {
    /// `SessionStart`.
    SessionStart,
    /// `UserPromptSubmit`.
    UserPromptSubmit,
    /// `PreToolUse`.
    PreToolUse,
    /// `PermissionRequest`.
    PermissionRequest,
    /// `PostToolUse`.
    PostToolUse,
    /// `PostToolUseFailure`.
    PostToolUseFailure,
    /// `Stop`.
    Stop,
}

/// The lane of a hook invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookInvocationLane {
    /// Assistant work.
    AssistantWork,
    /// Before a tool.
    ToolBefore,
    /// After a tool.
    ToolAfter,
}

/// The type inferred from [`hook_invocation_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookInvocationRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `hookInvocation`.
    pub kind: HookInvocationRowKind,
    /// The invocation.
    pub hook_invocation_id: String,
    /// The hook event.
    pub hook_event_name: HookEventName,
    /// The number of hooks.
    pub hook_count: u64,
    /// The state.
    pub state: HookRunState,
    /// Started at.
    pub started_at: i64,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// The duration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// The lane.
    pub lane: HookInvocationLane,
    /// The anchoring tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_tool_call_id: Option<String>,
    /// The executions.
    pub executions: Vec<HookExecutionProjection>,
}

/// The payload of a timeline marker (`timelineMarkerPayloadSchema`).
/// compact.status=cancelled means an auto compact was stopped; the failed terminal state is
/// failed.
pub fn timeline_marker_payload_schema() -> Schema {
    union(vec![
        object([
            ("type", literal("compact")),
            ("origin", enum_(&["manual", "auto"])),
            (
                "status",
                enum_(&["running", "success", "failed", "noop", "cancelled"]),
            ),
            ("tokensBefore", number().optional()),
            ("tokensAfter", number().optional()),
            ("summaryRef", string().optional()),
        ]),
        // At the head of a child session (forkTimelineIsBoundary).
        object([
            ("type", literal("forkNotice")),
            ("parentSessionId", string()),
            ("parentRowId", number()),
        ]),
        // In the parent (optional display).
        object([
            ("type", literal("forkCreated")),
            ("childSessionId", string()),
            ("atRowId", number()),
        ]),
        object([
            ("type", literal("modelChange")),
            ("fromProvider", string()),
            ("fromModel", string()),
            ("toProvider", string()),
            ("toModel", string()),
            ("toThought", string()),
        ]),
        object([
            ("type", literal("modelChange")),
            // An explicit nothing->X model boundary has no source; never keeps the two source
            // fields from appearing alone, so the renderer never receives half a provider /
            // model pair.
            ("fromProvider", never().optional()),
            ("fromModel", never().optional()),
            ("toProvider", string()),
            ("toModel", string()),
            ("toThought", string()),
        ]),
        object([
            ("type", literal("goalSet")),
            ("objective", string()),
            ("previousObjective", string().optional()),
        ]),
        object([
            ("type", literal("goalVerify")),
            ("iteration", number()),
            (
                "outcome",
                enum_(&["running", "pass", "notSatisfied", "failed"]),
            ),
            ("detail", string().optional()),
        ]),
        object([
            ("type", literal("retryNotice")),
            ("attempt", number()),
            ("reasonCode", string()),
        ]),
        // The receipt of a workspace domain action on the timeline.
        object([
            ("type", literal("checkpointRestored")),
            ("checkpointId", string()),
        ]),
    ])
}

/// Who started a compaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompactMarkerOrigin {
    /// Manual.
    Manual,
    /// Automatic.
    Auto,
}

/// The status of a compaction marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompactMarkerStatus {
    /// Running.
    Running,
    /// Succeeded.
    Success,
    /// Failed.
    Failed,
    /// Nothing to do.
    Noop,
    /// Cancelled.
    Cancelled,
}

/// The outcome of a goal verification marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalVerifyMarkerOutcome {
    /// Running.
    Running,
    /// Passed.
    Pass,
    /// Not satisfied.
    NotSatisfied,
    /// Failed.
    Failed,
}

/// The type inferred from [`timeline_marker_payload_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TimelineMarkerPayload {
    /// A compaction.
    Compact {
        /// Who started it.
        origin: CompactMarkerOrigin,
        /// The status.
        status: CompactMarkerStatus,
        /// Tokens before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_before: Option<u64>,
        /// Tokens after.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_after: Option<u64>,
        /// The summary reference.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_ref: Option<String>,
    },
    /// The head of a forked child session.
    ForkNotice {
        /// The parent session.
        parent_session_id: String,
        /// The parent row.
        parent_row_id: u64,
    },
    /// A fork was created from the parent.
    ForkCreated {
        /// The child session.
        child_session_id: String,
        /// The row it forked at.
        at_row_id: u64,
    },
    /// A model change; `from*` are both present or both absent.
    ModelChange {
        /// The previous provider.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_provider: Option<String>,
        /// The previous model.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_model: Option<String>,
        /// The new provider.
        to_provider: String,
        /// The new model.
        to_model: String,
        /// The new thought level.
        to_thought: String,
    },
    /// A goal was set.
    GoalSet {
        /// The objective.
        objective: String,
        /// The previous objective.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_objective: Option<String>,
    },
    /// A goal verification.
    GoalVerify {
        /// The iteration.
        iteration: u64,
        /// The outcome.
        outcome: GoalVerifyMarkerOutcome,
        /// The detail.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// A retry notice.
    RetryNotice {
        /// The attempt.
        attempt: u64,
        /// The reason.
        reason_code: String,
    },
    /// A checkpoint was restored.
    CheckpointRestored {
        /// The checkpoint.
        checkpoint_id: String,
    },
}

/// The marker lane (`timelineMarkerLaneSchema`). The placement is decided by the CLI
/// projection; the UI only assembles by lane and must not infer it from the marker type.
/// - assistantWork: assistant work activity (compact), goes into the "worked" fold group;
/// - turnTailBoundary: the turn tail boundary (goalVerify / forkNotice), stays at the end of
///   the turn, not folded;
/// - lightBoundary: the light boundary at the turn top (modelChange), rendered before the user
///   input.
///
/// Optional = old snapshot compatibility (when absent the UI maps by marker type).
pub fn timeline_marker_lane_schema() -> Schema {
    enum_(&["assistantWork", "turnTailBoundary", "lightBoundary"])
}

/// The type inferred from [`timeline_marker_lane_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimelineMarkerLane {
    /// Assistant work.
    AssistantWork,
    /// The turn tail boundary.
    TurnTailBoundary,
    /// The light boundary.
    LightBoundary,
}

/// The timeline marker row (`timelineMarkerRowSchema`).
pub fn timeline_marker_row_schema() -> Schema {
    row_object([
        ("kind", literal("timelineMarker")),
        // Required for markers the user triggered.
        ("sourceCommandId", string().optional()),
        ("lane", timeline_marker_lane_schema().optional()),
        ("marker", timeline_marker_payload_schema()),
    ])
}

literal_tag!(
    /// `kind: "timelineMarker"`.
    TimelineMarkerRowKind => "timelineMarker"
);

/// The type inferred from [`timeline_marker_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMarkerRow {
    /// The base fields.
    #[serde(flatten)]
    pub base: RowBase,
    /// Always `timelineMarker`.
    pub kind: TimelineMarkerRowKind,
    /// The source command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    /// The lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<TimelineMarkerLane>,
    /// The marker.
    pub marker: TimelineMarkerPayload,
}

/// Any conversation row (`conversationRowSchema`).
pub fn conversation_row_schema() -> Schema {
    zc_schema::discriminated_union(
        "kind",
        vec![
            turn_header_row_schema(),
            user_input_row_schema(),
            assistant_text_row_schema(),
            reasoning_row_schema(),
            tool_call_row_schema(),
            artifact_row_schema(),
            subagent_row_schema(),
            hook_invocation_row_schema(),
            timeline_marker_row_schema(),
        ],
    )
}

tagged_union! {
    /// The type inferred from [`conversation_row_schema`] (`ConversationRow`).
    pub enum ConversationRow("kind") {
        /// A turn header.
        TurnHeader(Box<TurnHeaderRow>) = "turnHeader",
        /// A user input.
        UserInput(Box<UserInputRow>) = "userInput",
        /// Assistant text.
        AssistantText(Box<AssistantTextRow>) = "assistantText",
        /// Reasoning.
        Reasoning(Box<ReasoningRow>) = "reasoning",
        /// A tool call.
        ToolCall(Box<ToolCallRow>) = "toolCall",
        /// An artifact.
        Artifact(Box<ArtifactRow>) = "artifact",
        /// A subagent.
        Subagent(Box<SubagentRow>) = "subagent",
        /// A hook invocation.
        HookInvocation(Box<HookInvocationRow>) = "hookInvocation",
        /// A timeline marker.
        TimelineMarker(Box<TimelineMarkerRow>) = "timelineMarker",
    }
}

impl ConversationRow {
    /// The base fields of the row.
    pub fn base(&self) -> &RowBase {
        match self {
            ConversationRow::TurnHeader(row) => &row.base,
            ConversationRow::UserInput(row) => &row.base,
            ConversationRow::AssistantText(row) => &row.base,
            ConversationRow::Reasoning(row) => &row.base,
            ConversationRow::ToolCall(row) => &row.base,
            ConversationRow::Artifact(row) => &row.base,
            ConversationRow::Subagent(row) => &row.base,
            ConversationRow::HookInvocation(row) => &row.base,
            ConversationRow::TimelineMarker(row) => &row.base,
        }
    }

    /// The kind of the row.
    pub fn kind(&self) -> ConversationRowKind {
        match self {
            ConversationRow::TurnHeader(_) => ConversationRowKind::TurnHeader,
            ConversationRow::UserInput(_) => ConversationRowKind::UserInput,
            ConversationRow::AssistantText(_) => ConversationRowKind::AssistantText,
            ConversationRow::Reasoning(_) => ConversationRowKind::Reasoning,
            ConversationRow::ToolCall(_) => ConversationRowKind::ToolCall,
            ConversationRow::Artifact(_) => ConversationRowKind::Artifact,
            ConversationRow::Subagent(_) => ConversationRowKind::Subagent,
            ConversationRow::HookInvocation(_) => ConversationRowKind::HookInvocation,
            ConversationRow::TimelineMarker(_) => ConversationRowKind::TimelineMarker,
        }
    }
}

/// The kind of a row (`ConversationRow["kind"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationRowKind {
    /// `turnHeader`.
    TurnHeader,
    /// `userInput`.
    UserInput,
    /// `assistantText`.
    AssistantText,
    /// `reasoning`.
    Reasoning,
    /// `toolCall`.
    ToolCall,
    /// `artifact`.
    Artifact,
    /// `subagent`.
    Subagent,
    /// `hookInvocation`.
    HookInvocation,
    /// `timelineMarker`.
    TimelineMarker,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn round_trip(sample: Value) -> ConversationRow {
        let parsed = conversation_row_schema()
            .parse(&sample)
            .expect("the row is valid");
        assert_eq!(parsed, sample);
        let typed: ConversationRow =
            zc_schema::typed::from_value(parsed).expect("the row deserializes");
        let back = serde_json::to_value(&typed).expect("the row serializes");
        assert_eq!(
            zc_json::stringify::to_string(&back),
            zc_json::stringify::to_string(&sample)
        );
        typed
    }

    #[test]
    fn rows_round_trip() {
        let header = json!({
            "rowId": 1, "turnId": "t1", "entityId": "e", "createdAt": 5, "createdAtSeq": 2,
            "actions": {"canFork": true, "editDisposition": "fork"},
            "kind": "turnHeader", "origin": "workflowLaunch", "executionKind": "controlOnly",
            "state": "completedSuccess", "startedAt": 5, "endedAt": 9, "activeMs": 3.5,
            "outputTokens": 7, "workSegments": [{"segmentId": "s", "startedAt": 5, "activeMs": 1}],
            "fileChanges": {"additions": 1, "deletions": 0, "files": 1, "state": "active"}
        });
        let typed = round_trip(header);
        assert_eq!(typed.kind(), ConversationRowKind::TurnHeader);
        assert_eq!(typed.base().row_id, 1);

        let artifact = json!({
            "rowId": 2, "turnId": "t1", "createdAt": 5, "createdAtSeq": 3, "kind": "artifact",
            "artifactVersionId": "v", "logicalArtifactKey": "k", "displayName": "d",
            "artifactType": "md", "mimeType": "text/markdown", "sizeBytes": 3,
            "sha256": "a".repeat(64), "ref": "r", "state": "current"
        });
        round_trip(artifact);

        let hook = json!({
            "rowId": 3, "turnId": "t1", "createdAt": 5, "createdAtSeq": 4, "kind": "hookInvocation",
            "hookInvocationId": "h", "hookEventName": "PostToolUseFailure", "hookCount": 1,
            "state": "failed", "startedAt": 5, "lane": "toolAfter",
            "executions": [{"hookRunId": "r", "hookIndex": 0, "didExecute": true, "state": "failed",
                "outcome": "timed_out", "startedAt": 5, "displayName": "lint", "sourceKind": "project"}]
        });
        round_trip(hook);
    }

    #[test]
    fn marker_payloads_follow_the_union() {
        let marker = |payload: Value| {
            json!({
                "rowId": 4, "turnId": "t", "createdAt": 1, "createdAtSeq": 1,
                "kind": "timelineMarker", "lane": "lightBoundary", "marker": payload
            })
        };
        round_trip(marker(json!({
            "type": "modelChange", "fromProvider": "a", "fromModel": "b",
            "toProvider": "c", "toModel": "d", "toThought": "high"
        })));
        round_trip(marker(json!({
            "type": "modelChange", "toProvider": "c", "toModel": "d", "toThought": "high"
        })));
        let half = marker(json!({
            "type": "modelChange", "fromProvider": "a", "toProvider": "c", "toModel": "d",
            "toThought": "high"
        }));
        assert!(conversation_row_schema().parse(&half).is_err());
        round_trip(marker(
            json!({"type": "checkpointRestored", "checkpointId": "c"}),
        ));
    }

    #[test]
    fn bad_rows_are_rejected() {
        let artifact = json!({
            "rowId": 2, "turnId": "t1", "createdAt": 5, "createdAtSeq": 3, "kind": "artifact",
            "artifactVersionId": "v", "logicalArtifactKey": "k", "displayName": "d",
            "artifactType": "md", "mimeType": "text/markdown", "sizeBytes": 3,
            "sha256": "A".repeat(64), "ref": "r", "state": "current"
        });
        assert!(conversation_row_schema().parse(&artifact).is_err());
        let unknown_kind =
            json!({"rowId": 1, "turnId": "t", "createdAt": 1, "createdAtSeq": 1, "kind": "nope"});
        assert!(conversation_row_schema().parse(&unknown_kind).is_err());
        assert!(serde_json::from_value::<ConversationRow>(unknown_kind).is_err());
    }
}
