//! Port of `packages/shared/src/zcode-protocol-v4/command.ts`: the command layer: the envelope,
//! the ACK and the payloads of every command.
//!
//! A conversation rewind has no command of its own (decided: it is the UI entry of
//! editUserQuery); a workspace-only file undo goes through applyFileRewind and does not truncate
//! the chat history.
//!
//! Differences from the TypeScript:
//! - `commandPayloadSchemas` (an object of schemas) is [`command_payload_schema`] keyed by
//!   [`CommandType`]; `CommandPayloadMap` has no Rust counterpart: a validated payload stays a
//!   `serde_json::Value` in [`CommandEnvelope`].
//! - `parseCommandEnvelope` returns `Result<CommandEnvelope, SchemaError>`.
//! - `CommandResult` (a discriminated union whose first member is discriminated by an enum of
//!   three types) is [`CommandResult`]: the typed `type` plus the other fields in wire order.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{
    Issue, IssueSpec, PathSegment, Schema, SchemaError, array, boolean, discriminated_union, enum_,
    literal, number, object, record, string, union, unknown,
};

use super::attachment_ref::attachment_ref_schema;
use super::core::{conversation_row_target_schema, timestamp_schema};
use super::create_session_config::create_session_requested_config_schema;
use super::input_intent::conversation_input_source_schema;
use super::shared_context_ref::shared_context_ref_schema;
use super::submission::submission_mode_schema;
use super::transport::v4_conversation_file_rewind_preview_result_schema;
use super::workflow_run_settings_command::{
    amend_workflow_run_settings_payload_schema, amend_workflow_run_settings_result_schema,
};
use super::workspace_hook_review::{
    request_workspace_hook_review_target_schema, workspace_hook_review_command_target_schema,
    workspace_hook_review_decision_schema, workspace_hook_trust_revoke_target_schema,
};
use crate::bots::{bot_group_input_source_schema, zcode_automation_bot_delivery_target_schema};
use crate::conversation_selection::conversation_quotes_schema;
use crate::dynamic_workflow_feature::{DYNAMIC_WORKFLOW_MODES, DynamicWorkflowMode};
use crate::highspeed::highspeed_message_meta_schema;
use crate::local_ttft::{local_ttft_clock_schema, local_ttft_context_schema};
use crate::model_execution::model_execution_schema;
use crate::model_selection::model_selection_schema;
use crate::zcode_protocol::index::{
    zcode_browser_ambient_context_schema, zcode_protocol_mcp_server_schema,
};

pub use super::shared_context_ref::SharedContextRef;
pub use super::workflow_command_rejections::*;

fn custom_issue(message: &str, path: &str) -> IssueSpec {
    IssueSpec::custom(message).path(vec![PathSegment::Key(path.to_string())])
}

fn is_present(value: &Value, key: &str) -> bool {
    match value.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(_) => true,
    }
}

/// The execution-material invariant shared by sendText / editUserQuery / sendQueuedNow:
/// modelExecution may only attach to this submission's modelSelection; supplying credentials
/// alone without a selection is forbidden (after a rewind of a historical message the old
/// credentials are not reused).
fn require_model_selection_for_execution(payload: &Value, context: &mut zc_schema::RefineCtx) {
    if is_present(payload, "modelExecution") && !is_present(payload, "modelSelection") {
        context.add_issue(custom_issue(
            "modelExecution requires modelSelection",
            "modelExecution",
        ));
    }
}

fn dynamic_workflow_mode_values() -> Vec<&'static str> {
    DYNAMIC_WORKFLOW_MODES
        .map(DynamicWorkflowMode::as_str)
        .to_vec()
}

fn delivery_schema() -> Schema {
    enum_(&["startNow", "queue", "guide"])
}

fn held_queue_disposition_schema() -> Schema {
    enum_(&["clearQueueAndSend", "keepQueueAndSend"])
}

fn empty_object() -> Schema {
    object(Vec::<(&str, Schema)>::new())
}

crate::wire_string_enum! {
    /// `keyof typeof commandPayloadSchemas`.
    pub enum CommandType {
        /// `"createSession"`
        CreateSession = "createSession",
        /// `"createSelectionSideSession"`
        CreateSelectionSideSession = "createSelectionSideSession",
        /// `"sendText"`
        SendText = "sendText",
        /// `"sendGoalCommand"`
        SendGoalCommand = "sendGoalCommand",
        /// `"stop"`
        Stop = "stop",
        /// `"compact"`
        Compact = "compact",
        /// `"forkAssistant"`
        ForkAssistant = "forkAssistant",
        /// `"applyFileRewind"`
        ApplyFileRewind = "applyFileRewind",
        /// `"editUserQuery"`
        EditUserQuery = "editUserQuery",
        /// `"retryTurn"`
        RetryTurn = "retryTurn",
        /// `"setAssistantFeedback"`
        SetAssistantFeedback = "setAssistantFeedback",
        /// `"setHighspeedMetrics"`
        SetHighspeedMetrics = "setHighspeedMetrics",
        /// `"sendQueuedNow"`
        SendQueuedNow = "sendQueuedNow",
        /// `"editQueueItem"`
        EditQueueItem = "editQueueItem",
        /// `"reorderQueueItem"`
        ReorderQueueItem = "reorderQueueItem",
        /// `"deleteQueueItem"`
        DeleteQueueItem = "deleteQueueItem",
        /// `"setAutoDrain"`
        SetAutoDrain = "setAutoDrain",
        /// `"resolveInteraction"`
        ResolveInteraction = "resolveInteraction",
        /// `"respondWorkspaceHookReview"`
        RespondWorkspaceHookReview = "respondWorkspaceHookReview",
        /// `"toggleWorkspaceHookReviewItem"`
        ToggleWorkspaceHookReviewItem = "toggleWorkspaceHookReviewItem",
        /// `"revokeWorkspaceHookTrust"`
        RevokeWorkspaceHookTrust = "revokeWorkspaceHookTrust",
        /// `"requestWorkspaceHookReview"`
        RequestWorkspaceHookReview = "requestWorkspaceHookReview",
        /// `"snoozeInteractionAutoResolution"`
        SnoozeInteractionAutoResolution = "snoozeInteractionAutoResolution",
        /// `"switchModelConfig"`
        SwitchModelConfig = "switchModelConfig",
        /// `"switchCollaborationMode"`
        SwitchCollaborationMode = "switchCollaborationMode",
        /// `"setFollowupMode"`
        SetFollowupMode = "setFollowupMode",
        /// `"pauseGoal"`
        PauseGoal = "pauseGoal",
        /// `"resumeGoal"`
        ResumeGoal = "resumeGoal",
        /// `"cancelBackgroundWork"`
        CancelBackgroundWork = "cancelBackgroundWork",
        /// `"resumeWorkflowRun"`
        ResumeWorkflowRun = "resumeWorkflowRun",
        /// `"startSavedWorkflow"`
        StartSavedWorkflow = "startSavedWorkflow",
        /// `"amendWorkflowRunSettings"`
        AmendWorkflowRunSettings = "amendWorkflowRunSettings",
        /// `"renameSession"`
        RenameSession = "renameSession",
        /// `"deleteSession"`
        DeleteSession = "deleteSession",
        /// `"discardSharedContext"`
        DiscardSharedContext = "discardSharedContext",
    }
}

fn send_text_payload_schema() -> Schema {
    object([
        ("text", string()),
        ("attachments", array(attachment_ref_schema()).optional()),
        // Desktop Cmd/Ctrl+Enter only overrides this busy input, not the session followupMode.
        // startNow preempts the current turn atomically in the CLI, without queue admission.
        ("requestedDelivery", delivery_schema().optional()),
        (
            "browserAmbientContext",
            zcode_browser_ambient_context_schema().optional(),
        ),
        // A share handover allows only one imported context of the current session; the full
        // body is resolved by the runtime from the persisted provenance and cannot come with the
        // command from the renderer.
        (
            "context_refs",
            array(shared_context_ref_schema()).max(1).optional(),
        ),
        // The source marker of a plugin UI sending on behalf (ui/message); persisted with the
        // intent and projected onto the userInput row.
        ("source", conversation_input_source_schema().optional()),
        (
            "heldQueueDisposition",
            held_queue_disposition_schema().optional(),
        ),
        // The queueItemId set seen when the paused-queue confirmation opened. The CLI checks it
        // before clear / keep, so concurrent adds / removes from desktop / phone do not dispose
        // of new queue items the user never confirmed.
        (
            "expectedHeldQueueItemIds",
            array(string().min(1)).optional(),
        ),
        // During the migration old senders may omit these; CLI admission pins the current
        // session selection into the canonical intent. Once the renderer switch is done,
        // first-party user submissions always carry both explicitly.
        ("modelSelection", model_selection_schema().optional()),
        ("mode", submission_mode_schema().optional()),
        ("planEnabled", boolean().optional()),
        // This execution still uses the standard selection above; this only carries
        // non-persisted semantics, dynamic authentication and the child policy. Only accepted
        // for idle startNow, so secrets / tickets never enter the ordinary CommandInbox.
        ("modelExecution", model_execution_schema().optional()),
        // The highspeed card snapshot enters message.data with the input fact; it holds no
        // runtime credential or header. The model and credentials accelerating this turn go
        // through modelSelection + modelExecution above, see
        // docs/highspeed/highspeed-access-mode-migration.md.
        ("highspeedMeta", highspeed_message_meta_schema().optional()),
        ("automationId", string().min(1).optional()),
        ("offPeakTaskId", string().min(1).optional()),
        ("offPeakRunType", enum_(&["init", "resume"]).optional()),
        // The bot source is only injected by the host, for CronCreate to read and persist the
        // push-back address within the current turn.
        (
            "botDeliveryTarget",
            zcode_automation_bot_delivery_target_schema().optional(),
        ),
        ("inputOrigin", enum_(&["desktop", "mobile"]).optional()),
        ("botGroupSource", bot_group_input_source_schema().optional()),
        (
            "conversationQuotes",
            conversation_quotes_schema().optional(),
        ),
        // Later user inputs of a scheduled-task session must keep the turn-scoped tool surface
        // isolated too; automationId cannot be borrowed, or an ordinary user input would be
        // marked as an automation dispatch.
        ("toolDisallowlist", array(string().min(1)).optional()),
    ])
    .super_refine(|payload, context| {
        if is_present(payload, "automationId") && is_present(payload, "offPeakTaskId") {
            context.add_issue(IssueSpec::custom(
                "automationId and offPeakTaskId are mutually exclusive",
            ));
        }
        if is_present(payload, "offPeakRunType") && !is_present(payload, "offPeakTaskId") {
            context.add_issue(custom_issue(
                "offPeakRunType requires offPeakTaskId",
                "offPeakRunType",
            ));
        }
        require_model_selection_for_execution(payload, context);
    })
}

/// The payload schema of one command (section 6.4, the full set of command payloads).
pub fn command_payload_schema(command_type: CommandType) -> Schema {
    use CommandType as T;
    match command_type {
        // firstInput omitted: a phase=draft empty session; present: turnHeader + userInput rows
        // directly.
        T::CreateSession => object([
            // The host reserves ownership with a stable id; the CLI still refuses to overwrite an
            // existing session.
            ("sessionId", string().min(1).optional()),
            (
                "additionalDirectories",
                array(string().min(1)).max(256).optional(),
            ),
            ("workspaceId", string()),
            ("permissionScope", literal("session").optional()),
            (
                "firstInput",
                object([
                    ("text", string()),
                    ("attachments", array(attachment_ref_schema()).optional()),
                    ("modelSelection", model_selection_schema().optional()),
                    ("mode", submission_mode_schema().optional()),
                    ("planEnabled", boolean().optional()),
                ])
                .optional(),
            ),
            (
                "config",
                create_session_requested_config_schema().optional(),
            ),
            // MCP is start-up configuration of the runtime and must enter the record once with
            // create; it cannot be added after the first message.
            (
                "mcpServers",
                array(zcode_protocol_mcp_server_schema()).optional(),
            ),
            // The Off-Peak tool surface flag, equivalent to legacy session/create: V4
            // createSession is the actual creation path of new desktop sessions, and without it
            // OffPeakCreate / OffPeakList are never registered. Additive; an old CLI's z.object
            // silently drops the key (fail-closed).
            ("offPeakToolEnabled", boolean().optional()),
            // The rollout flag of dynamic workflows, the same pattern as offPeakToolEnabled.
            ("dynamicWorkflowEnabled", boolean().optional()),
            // The rollout mode goes with the boolean (launch.md "On demand: activation"); an old
            // CLI's z.object drops it silently.
            (
                "dynamicWorkflowMode",
                enum_(&dynamic_workflow_mode_values()).optional(),
            ),
        ]),
        // The parent session is given by envelope.sessionId; the server derives the full run
        // configuration from the parent record. With firstInput the child starts its first
        // ordinary input right after creation; without it the side screen stays empty.
        T::CreateSelectionSideSession => object([(
            "firstInput",
            object([
                ("text", string().trim().min(1)),
                // A submitted recommendation only overrides the complete selection of the new
                // child; omitted, the parent runtime is inherited.
                ("modelSelection", model_selection_schema().optional()),
            ])
            .optional(),
        )]),
        // Decided by inputRouting: startNow / enqueue / guide / choice. heldQueueDisposition:
        // required in the held state (inputRouting.mode=choice); clear empties the queue then
        // startNow, keep keeps the queue and startNow right away.
        T::SendText => send_text_payload_schema(),
        T::SendGoalCommand => object([
            ("text", string()),
            ("displayText", string().optional()),
            ("modelSelection", model_selection_schema().optional()),
            ("mode", submission_mode_schema().optional()),
            ("planEnabled", boolean().optional()),
            (
                "heldQueueDisposition",
                held_queue_disposition_schema().optional(),
            ),
            (
                "expectedHeldQueueItemIds",
                array(string().min(1)).optional(),
            ),
        ]),
        // From activeWorks; the CLI uses it to refuse a late Stop that would kill an unrelated
        // later execution.
        T::Stop => object([("expectedForegroundExecutionId", string().min(1).optional())]),
        // compact is an input-type maintenance command: executed at once when idle, entering the
        // FIFO when busy / held. Admission is unrelated to the current revision, so no CAS;
        // sourceCommandId gives the idempotence boundary.
        T::Compact => empty_object(),
        // Available on stable assistant rows while running.
        T::ForkAssistant => object([("target", conversation_row_target_schema())]),
        T::ApplyFileRewind => object([("target", conversation_row_target_schema())]),
        T::EditUserQuery => object([
            ("target", conversation_row_target_schema()),
            ("newText", string()),
            (
                "conversationQuotes",
                conversation_quotes_schema().optional(),
            ),
            ("attachments", array(attachment_ref_schema()).optional()),
            // An edit-and-resend counts as a new active submission: only the card and execution
            // material freshly prepared for it are accepted, old credentials of the rewound
            // historical message are not reused.
            ("modelSelection", model_selection_schema().optional()),
            ("modelExecution", model_execution_schema().optional()),
            ("highspeedMeta", highspeed_message_meta_schema().optional()),
            // Default preserve: only switch the conversation branch; rewind first restores that
            // turn's files safely.
            ("workspaceMode", enum_(&["preserve", "rewind"]).optional()),
        ])
        .super_refine(require_model_selection_for_execution),
        T::RetryTurn => object([("target", conversation_row_target_schema())]),
        // (2026-09-12): the old setToolWidgetState / setSessionPluginUiState were deleted: the
        // widgetState of plugin UIs went back to the host renderer's memory and is no longer
        // written to CLI session storage; model-visible information goes through
        // ui/update-model-context.
        T::SetAssistantFeedback => object([
            ("target", conversation_row_target_schema()),
            ("feedback", enum_(&["like", "dislike"]).nullable()),
        ]),
        T::SetHighspeedMetrics => object([
            ("target", conversation_row_target_schema()),
            ("regularTps", number().positive()),
            ("outputTokens", number().int().nonnegative()),
            ("durationMs", number().nonnegative()),
            ("highspeedTps", number().positive()),
            ("savedDurationMs", number().nonnegative()),
            ("modelDurationMs", number().nonnegative().optional()),
            ("toolDurationMs", number().nonnegative().optional()),
            ("otherDurationMs", number().nonnegative().optional()),
        ]),
        T::SendQueuedNow => object([
            ("queueItemId", string()),
            // A manual promotion lets the renderer add same-card execution material to the
            // original queue item; credentials never enter the persisted queue.
            ("modelSelection", model_selection_schema().optional()),
            ("modelExecution", model_execution_schema().optional()),
            ("highspeedMeta", highspeed_message_meta_schema().optional()),
        ])
        .super_refine(require_model_selection_for_execution),
        T::EditQueueItem => object([("queueItemId", string()), ("newText", string())]),
        // beforeQueueItemId = null moves it to the end of the queue.
        T::ReorderQueueItem => object([
            ("queueItemId", string()),
            ("beforeQueueItemId", string().nullable()),
        ]),
        T::DeleteQueueItem => object([("queueItemId", string())]),
        T::SetAutoDrain => object([("autoDrain", boolean())]),
        // First come first served, late ones noop (reasonCode=proto.alreadyResolved).
        T::ResolveInteraction => object([
            ("interactionId", string()),
            (
                "answer",
                object([
                    ("optionId", string().optional()),
                    ("freeText", string().optional()),
                    // (elicitation receipts converged): the multi-question answers and
                    // annotations of AskUserQuestion / plan-approval travel losslessly. With
                    // action the CLI broker maps accept / decline / cancel exactly (content goes
                    // straight to the old userInput response semantics); without it the
                    // optionId / freeText compatibility path stays, old clients behave the same.
                    ("action", enum_(&["accept", "decline", "cancel"]).optional()),
                    ("content", record(string(), unknown()).optional()),
                ]),
            ),
        ]),
        T::RespondWorkspaceHookReview => workspace_hook_review_command_target_schema()
            .extend([("decision", workspace_hook_review_decision_schema())]),
        T::ToggleWorkspaceHookReviewItem => workspace_hook_review_command_target_schema().extend([
            ("reviewItemId", string().trim().min(1)),
            ("enabled", boolean()),
        ]),
        T::RevokeWorkspaceHookTrust => union(vec![
            workspace_hook_review_command_target_schema()
                .extend([("reviewItemIds", array(string().trim().min(1)).min(1))]),
            workspace_hook_trust_revoke_target_schema(),
        ]),
        // Soft gate: opens a review flow on demand; it clones the revoke non-flow target but
        // without hookDeclarationDigests.
        T::RequestWorkspaceHookReview => request_workspace_hook_review_target_schema(),
        // The first effective action of AskUserQuestion pauses this automatic end for good;
        // repeated / late calls are idempotent noops.
        T::SnoozeInteractionAutoResolution => object([("interactionId", string())]),
        T::SwitchModelConfig => object([
            ("provider", string()),
            ("model", string()),
            ("thought", string()),
        ]),
        // Additive (the frozen surface evolves backed by golden tests): switching the agent
        // collaboration mode. Value range = the switchable subset of core CollaborationMode
        // (auto is not user-switchable and does not enter the UI command surface).
        T::SwitchCollaborationMode => {
            object([("mode", enum_(&["build", "edit", "plan", "yolo", "guarded"]))])
        }
        T::SetFollowupMode => object([("mode", enum_(&["queue", "guide"]))]),
        T::PauseGoal => empty_object(),
        T::ResumeGoal => empty_object(),
        T::CancelBackgroundWork => object([("workId", string())]),
        // cancel & resume: resume a dwf run that was cancelled / interrupted by process death.
        // workId equals runId (the same identity equation as cancelBackgroundWork); `name` is
        // optional and feeds the subject of the completion notification after the resume (the
        // original CreateWorkflow tool input is unavailable after a restart). Deliberately
        // without baseRevision: the same kind as cancelBackgroundWork (the workflowRuns surface
        // is revision-free, a false CAS failure would only hurt). The gate is on the CLI side
        // (resumable set = cancelled plus failed+Interrupted), refusals come back in the ACK as
        // fault.command.workflowRunResumeRejected.<reason>.
        T::ResumeWorkflowRun => object([("workId", string()), ("name", string().optional())]),
        // startSavedWorkflow: the hub's "run" no longer synthesizes conversation text, it asks
        // the agent directly to launch a saved workflow in a new session. The same kind as
        // cancelBackgroundWork / resumeWorkflowRun: no baseRevision. name is filled by the agent
        // from the resolve result (invariant 6); the command takes no name override. Refusals
        // come back in the ACK as fault.command.savedWorkflowStartRejected.<reason> (vocabulary
        // in savedWorkflowStartRejectionReasonSchema of workflow-command-rejections.ts); a
        // missing capability (no dwf port) is V4CapabilityUnsupportedError (the same error as
        // resumeWorkflowRun).
        T::StartSavedWorkflow => object([
            ("name", string().min(1)),
            ("scope", enum_(&["project", "global"]).optional()),
            ("args", record(string(), unknown()).optional()),
        ]),
        // amendWorkflowRunSettings: the "configure" of a run card / detail page asks the agent
        // directly to revise the run with new settings, without a model turn. The payload, the
        // result and the rejection vocabulary are in workflow-run-settings-command.ts; a missing
        // capability is V4CapabilityUnsupportedError.
        T::AmendWorkflowRunSettings => amend_workflow_run_settings_payload_schema(),
        T::RenameSession => object([("title", string())]),
        T::DeleteSession => empty_object(),
        T::DiscardSharedContext => object([("contextId", string().trim().min(1))]).strict(),
    }
}

/// Only these two kinds of history management may start the control surface without an
/// executable model; every other command (new ones included) is denied by default.
pub fn is_session_history_management_command(command_type: CommandType) -> bool {
    matches!(
        command_type,
        CommandType::RenameSession | CommandType::DeleteSession
    )
}

/// `commandTypeSchema`.
pub fn command_type_schema() -> Schema {
    enum_(CommandType::VALUES)
}

/// The refusal of cancelBackgroundWork: when core answers explicitly "nothing was cancelled"
/// (the task does not exist / already ended / the type is not supported), it goes up as the
/// prefix plus the reason instead of an accepted that pretends success; the detail page tells
/// the user from it that this run is not running. The reason is core's stopBackgroundTask reason
/// without the `background_task_` prefix: not_found / not_running / cancel_not_supported.
pub const BACKGROUND_WORK_CANCEL_REJECTED_FAULT_PREFIX: &str =
    "fault.command.backgroundWorkCancelRejected.";

/// The CAS commands: the envelope must carry baseRevision.
pub const COMMANDS_REQUIRING_BASE_REVISION: [CommandType; 15] = [
    CommandType::ApplyFileRewind,
    CommandType::ForkAssistant,
    CommandType::EditUserQuery,
    CommandType::RetryTurn,
    CommandType::SetAssistantFeedback,
    CommandType::SendQueuedNow,
    CommandType::EditQueueItem,
    CommandType::ReorderQueueItem,
    CommandType::DeleteQueueItem,
    CommandType::SetAutoDrain,
    CommandType::SwitchModelConfig,
    CommandType::SwitchCollaborationMode,
    CommandType::SetFollowupMode,
    CommandType::PauseGoal,
    CommandType::ResumeGoal,
];

/// The commands that target a row.
pub const ROW_TARGETING_COMMANDS: [CommandType; 6] = [
    CommandType::ApplyFileRewind,
    CommandType::ForkAssistant,
    CommandType::EditUserQuery,
    CommandType::RetryTurn,
    CommandType::SetAssistantFeedback,
    CommandType::SetHighspeedMetrics,
];

// The envelope.

/// `commandEnvelopeSchema`.
pub fn command_envelope_schema() -> Schema {
    object([
        ("ttft", local_ttft_context_schema().optional()),
        // A uuid v7 generated by the client, unchanged on retries.
        ("commandId", string()),
        ("clientId", string()),
        // null for createSession.
        ("sessionId", string().nullable()),
        ("baseRevision", number().optional()),
        ("baseLogEpoch", string().trim().min(1).optional()),
        ("type", command_type_schema()),
        ("payload", unknown()),
        // The client clock, only for telemetry; the server uses it for no decision.
        ("issuedAt", timestamp_schema()),
    ])
}

/// The type inferred from [`command_envelope_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandEnvelope {
    /// The TTFT context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft: Option<Value>,
    /// The command id.
    pub command_id: String,
    /// The client id.
    pub client_id: String,
    /// The session (null for createSession).
    pub session_id: Option<String>,
    /// The base revision of CAS commands.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::zcode_task_types_core::js_number_opt"
    )]
    pub base_revision: Option<f64>,
    /// The base log epoch of row-targeting commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_log_epoch: Option<String>,
    /// The command type.
    #[serde(rename = "type")]
    pub type_: CommandType,
    /// The validated payload.
    pub payload: Value,
    /// The client time.
    pub issued_at: Value,
}

/// Validates the envelope and the payload by type (the envelope schema cannot relate the payload
/// statically; this is where it converges).
pub fn parse_command_envelope(value: &Value) -> Result<CommandEnvelope, SchemaError> {
    let envelope = command_envelope_schema().parse(value)?;
    let mut typed: CommandEnvelope = zc_schema::typed::from_value(envelope)
        .map_err(|error| SchemaError::custom(error.to_string()))?;
    let payload = command_payload_schema(typed.type_).parse(&typed.payload)?;
    if (COMMANDS_REQUIRING_BASE_REVISION.contains(&typed.type_) && typed.base_revision.is_none())
        || (ROW_TARGETING_COMMANDS.contains(&typed.type_) && typed.base_log_epoch.is_none())
    {
        let path = if typed.base_revision.is_none() {
            "baseRevision"
        } else {
            "baseLogEpoch"
        };
        return Err(SchemaError {
            issues: vec![
                Issue::custom("CAS commands require baseRevision and baseLogEpoch")
                    .at(vec![PathSegment::Key(path.to_string())])
                    .path_at(1),
            ],
        });
    }
    typed.payload = payload;
    Ok(typed)
}

// The ACK.

/// `commandResultSchema`.
pub fn command_result_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([
                (
                    "type",
                    enum_(&[
                        "createSession",
                        "createSelectionSideSession",
                        "forkAssistant",
                    ]),
                ),
                ("sessionId", string()),
                (
                    "input",
                    object([
                        ("delivery", delivery_schema()),
                        ("inputId", string()),
                        // The core admission ACK does not wait for TurnStarted; messageId may be
                        // filled in by a later event.
                        ("messageId", string().optional()),
                    ])
                    .optional(),
                ),
            ]),
            object([
                ("type", literal("resolveInteraction")),
                (
                    "resolvedBy",
                    object([("clientId", string()), ("optionId", string().optional())]),
                ),
            ]),
            object([
                ("type", literal("applyFileRewind")),
                ("applied", boolean()),
                (
                    "preview",
                    v4_conversation_file_rewind_preview_result_schema(),
                ),
                ("response", string()),
            ]),
            object([
                ("type", literal("editUserQuery")),
                // fork is only kept for decoding old ACKs; a new editUserQuery no longer creates
                // a child session.
                ("disposition", enum_(&["rewind", "fork", "blocked"])),
                ("sessionId", string().min(1)),
                ("reasonCode", string().min(1).optional()),
                (
                    "preview",
                    v4_conversation_file_rewind_preview_result_schema().optional(),
                ),
            ]),
            object([
                // The accepted ACK of startSavedWorkflow: runId joins the run card status /
                // notification / side panel of the launch turn; toolCallId = launch-<uuid> joins
                // the synthetic CreateWorkflow turn.
                ("type", literal("startSavedWorkflow")),
                ("runId", string().min(1)),
                ("toolCallId", string().min(1)),
            ]),
            amend_workflow_run_settings_result_schema(),
            object([
                // messageId is only filled in as side-channel attribution after TurnStarted; the
                // core admission ACK does not wait for the projection commit, so messageId cannot
                // be a requirement of an accepted input.
                ("type", literal("inputAccepted")),
                ("delivery", delivery_schema()),
                ("inputId", string()),
                ("messageId", string().optional()),
            ]),
            object([
                // A restart-discarded input used to return one undifferentiated fault, and the
                // renderer could not tell a runtime-local queue from a startNow that still needs
                // manual confirmation. delivery comes from the persisted session_input fact and
                // cannot be guessed by the client from the current UI phase.
                ("type", literal("inputDisposition")),
                ("delivery", delivery_schema()),
            ]),
        ],
    )
}

crate::wire_string_enum! {
    /// The `type` of a [`CommandResult`].
    pub enum CommandResultType {
        /// `"createSession"`
        CreateSession = "createSession",
        /// `"createSelectionSideSession"`
        CreateSelectionSideSession = "createSelectionSideSession",
        /// `"forkAssistant"`
        ForkAssistant = "forkAssistant",
        /// `"resolveInteraction"`
        ResolveInteraction = "resolveInteraction",
        /// `"applyFileRewind"`
        ApplyFileRewind = "applyFileRewind",
        /// `"editUserQuery"`
        EditUserQuery = "editUserQuery",
        /// `"startSavedWorkflow"`
        StartSavedWorkflow = "startSavedWorkflow",
        /// `"amendWorkflowRunSettings"`
        AmendWorkflowRunSettings = "amendWorkflowRunSettings",
        /// `"inputAccepted"`
        InputAccepted = "inputAccepted",
        /// `"inputDisposition"`
        InputDisposition = "inputDisposition",
    }
}

/// The type inferred from [`command_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandResult {
    /// The result type.
    #[serde(rename = "type")]
    pub type_: CommandResultType,
    /// The other fields, in wire order.
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

/// `commandAckSchema`.
pub fn command_ack_schema() -> Schema {
    object([
        // The App Memory switch adopted at session creation; old senders omit it, meaning
        // unknown.
        ("memoryEnabled", boolean().optional()),
        ("ttftExcluded", literal("capacity").optional()),
        ("commandId", string()),
        // accepted does not promise to survive across CLI processes; the final convergence goes
        // by the authoritative data (sourceCommandId).
        (
            "status",
            enum_(&[
                "accepted",
                "rejected",
                "stale",
                "duplicate",
                "noop",
                "failed",
            ]),
        ),
        // Required for rejected / stale / noop / failed; = a guard id or a fault code
        // (namespace).
        ("reasonCode", string().optional()),
        ("message", string().optional()),
        ("revisionAtDecision", number()),
        // duplicate replays the cached result; accepted may also carry it right away (fork).
        ("result", command_result_schema().optional()),
    ])
}

crate::wire_string_enum! {
    /// The status of a command ACK.
    pub enum CommandAckStatus {
        /// `"accepted"`
        Accepted = "accepted",
        /// `"rejected"`
        Rejected = "rejected",
        /// `"stale"`
        Stale = "stale",
        /// `"duplicate"`
        Duplicate = "duplicate",
        /// `"noop"`
        Noop = "noop",
        /// `"failed"`
        Failed = "failed",
    }
}

crate::wire_string_enum! {
    /// `ttftExcluded`.
    pub enum CommandAckTtftExcluded {
        /// `"capacity"`
        Capacity = "capacity",
    }
}

/// The type inferred from [`command_ack_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAck {
    /// The memory switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_enabled: Option<bool>,
    /// Excluded from TTFT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_excluded: Option<CommandAckTtftExcluded>,
    /// The command id.
    pub command_id: String,
    /// The status.
    pub status: CommandAckStatus,
    /// The reason code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The revision at the decision.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub revision_at_decision: f64,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<CommandResult>,
}

// commands/query.

/// `commandKeySchema`.
pub fn command_key_schema() -> Schema {
    object([
        // null only belongs to the global / createSession idempotence bucket; session commands
        // must carry sessionId.
        ("sessionId", string().nullable()),
        ("commandId", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`command_key_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandKey {
    /// The session (null for the global bucket).
    pub session_id: Option<String>,
    /// The command id.
    pub command_id: String,
}

/// `commandsQueryParamsSchema`.
pub fn commands_query_params_schema() -> Schema {
    object([
        ("commands", array(command_key_schema()).min(1).max(64)),
        ("clock", literal(true).optional()),
    ])
    .strict()
    .refine(
        |params| {
            params.get("clock") != Some(&Value::Bool(true))
                || params
                    .get("commands")
                    .and_then(Value::as_array)
                    .is_some_and(|commands| {
                        commands
                            .iter()
                            .all(|key| key.get("sessionId") == Some(&Value::Null))
                    })
        },
        "clock probes cannot query session commands",
    )
}

/// The type inferred from [`commands_query_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandsQueryParams {
    /// The commands to look up.
    pub commands: Vec<CommandKey>,
    /// A clock probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<bool>,
}

/// `commandQueryItemSchema`.
pub fn command_query_item_schema() -> Schema {
    object([
        ("key", command_key_schema()),
        (
            "result",
            union(vec![command_ack_schema(), literal("unknown")]),
        ),
    ])
    .strict()
}

/// The result of one queried command: the ACK or `"unknown"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CommandQueryItemResult {
    /// The ACK.
    Ack(Box<CommandAck>),
    /// `"unknown"`.
    Unknown(CommandQueryUnknown),
}

crate::wire_string_enum! {
    /// The literal `"unknown"`.
    pub enum CommandQueryUnknown {
        /// `"unknown"`
        Unknown = "unknown",
    }
}

/// The type inferred from [`command_query_item_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandQueryItem {
    /// The key.
    pub key: CommandKey,
    /// The result.
    pub result: CommandQueryItemResult,
}

/// `commandsQueryResultSchema`.
pub fn commands_query_result_schema() -> Schema {
    object([
        ("results", array(command_query_item_schema()).min(1).max(64)),
        ("clock", local_ttft_clock_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`commands_query_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandsQueryResult {
    /// The results.
    pub results: Vec<CommandQueryItem>,
    /// The clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<Value>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn envelope(command_type: &str, payload: Value) -> Value {
        json!({"commandId": "c", "clientId": "x", "sessionId": "s", "type": command_type,
            "payload": payload, "issuedAt": 1})
    }

    #[test]
    fn envelopes_validate_payload_and_cas() {
        let parsed =
            parse_command_envelope(&envelope("sendText", json!({"text": "hi"}))).expect("valid");
        assert_eq!(parsed.type_, CommandType::SendText);
        let error = parse_command_envelope(&envelope(
            "sendText",
            json!({"text": "hi", "modelExecution": {"selectionScope": "execution"}}),
        ))
        .expect_err("modelExecution needs modelSelection");
        assert!(
            error
                .to_string()
                .contains("modelExecution requires modelSelection")
        );
        let cas = parse_command_envelope(&envelope("pauseGoal", json!({})))
            .expect_err("CAS needs baseRevision");
        assert!(
            cas.to_string()
                .contains("CAS commands require baseRevision and baseLogEpoch")
        );
        assert!(parse_command_envelope(&envelope("bogus", json!({}))).is_err());
        assert!(is_session_history_management_command(
            CommandType::RenameSession
        ));
        assert_eq!(CommandType::VALUES.len(), 35);
    }

    #[test]
    fn acks_and_queries() {
        let ack = json!({"commandId": "c", "status": "accepted", "revisionAtDecision": 3,
            "result": {"type": "inputAccepted", "delivery": "queue", "inputId": "i"}});
        let parsed = command_ack_schema().parse(&ack).expect("valid ack");
        let typed: CommandAck = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let query = json!({"commands": [{"sessionId": "s", "commandId": "c"}], "clock": true});
        assert!(!commands_query_params_schema().safe_parse(&query).success);
        let item: CommandQueryItem = serde_json::from_value(json!({
            "key": {"sessionId": null, "commandId": "c"}, "result": "unknown"
        }))
        .expect("item");
        assert!(matches!(item.result, CommandQueryItemResult::Unknown(_)));
    }

    // From test/zcodeProtocolV4Telemetry.test.ts (setAssistantFeedback command schema).
    #[test]
    fn set_assistant_feedback_reuses_the_row_target_cas() {
        let parsed = parse_command_envelope(&json!({
            "commandId": "command-1", "clientId": "desktop-1", "sessionId": "session-1",
            "baseRevision": 3, "baseLogEpoch": "epoch-1", "type": "setAssistantFeedback",
            "payload": {"target": {"rowId": 7, "entityId": "assistant-message-1"},
                "feedback": null},
            "issuedAt": 1_700_000_000_000_i64
        }));
        assert!(parsed.is_ok(), "{parsed:?}");
        let envelope = json!({
            "commandId": "command-1", "clientId": "desktop-1", "sessionId": "session-1",
            "type": "setAssistantFeedback",
            "payload": {"target": {"rowId": 7, "entityId": "assistant-message-1"},
                "feedback": "like"},
            "issuedAt": 1_700_000_000_000_i64
        });
        assert!(parse_command_envelope(&envelope).is_err());
        let mut forged = envelope.clone();
        forged["baseRevision"] = json!(3);
        forged["baseLogEpoch"] = json!("epoch-1");
        forged["payload"]["target"]["messageId"] = json!("x");
        assert!(parse_command_envelope(&forged).is_err());
    }

    fn query_key(index: usize, session_id: Option<&str>) -> Value {
        json!({"sessionId": session_id, "commandId": format!("command-{index}")})
    }

    // From test/zcodeProtocolV4CommandQuery.test.ts (commands/query).
    #[test]
    fn commands_query_bounds_and_strictness() {
        use crate::zcode_protocol_v4::transport::V4_METHODS;
        assert_eq!(V4_METHODS.commands_query.as_str(), "v4/commands/query");
        let params = commands_query_params_schema();
        let one = params
            .parse(&json!({"commands": [query_key(1, None)]}))
            .expect("one key");
        assert_eq!(one["commands"].as_array().map(Vec::len), Some(1));
        let keys = |count: usize| -> Vec<Value> {
            (0..count)
                .map(|index| query_key(index, Some("session-1")))
                .collect()
        };
        let full = params
            .parse(&json!({"commands": keys(64)}))
            .expect("64 keys");
        assert_eq!(full["commands"].as_array().map(Vec::len), Some(64));
        assert!(!params.safe_parse(&json!({"commands": []})).success);
        assert!(!params.safe_parse(&json!({"commands": keys(65)})).success);
        assert!(
            !params
                .safe_parse(&json!({"commands": [query_key(1, Some("session-1"))],
                    "callerWorkspace": "/forged"}))
                .success
        );
        let result = commands_query_result_schema();
        let parsed = result
            .parse(&json!({"results": [
                {"key": query_key(1, Some("session-1")), "result": "unknown"},
                {"key": query_key(2, None), "result": {"commandId": "command-2",
                    "status": "failed", "reasonCode": "fault.command.inputDiscardedOnRestart",
                    "revisionAtDecision": 0}}
            ]}))
            .expect("results");
        let ids: Vec<&Value> = parsed["results"]
            .as_array()
            .expect("results")
            .iter()
            .map(|item| &item["key"]["commandId"])
            .collect();
        assert_eq!(ids, [&json!("command-1"), &json!("command-2")]);
        assert!(
            !result
                .safe_parse(&json!({"results": [{"key": query_key(1, Some("session-1")),
                    "result": "unknown", "extra": 1}]}))
                .success
        );
    }
}

/// The port of test/zcodeProtocolV4Command.test.ts, one Rust test per `it` (an `it.each` is one
/// test over its rows).
#[cfg(test)]
mod typescript_command_tests {
    use serde_json::json;

    use super::*;
    use crate::model_selection::model_selection_schema;
    use crate::zcode_protocol_v4::core::V4_WIRE_PROTOCOL_VERSION;
    use crate::zcode_protocol_v4::transport::hello_message_schema;
    use crate::zcode_protocol_v4::workflow_command_rejections::{
        SAVED_WORKFLOW_START_REJECTED_FAULT_PREFIX, saved_workflow_start_rejection_reason_schema,
    };
    use crate::zcode_protocol_v4::workflow_run_settings_command::{
        WORKFLOW_RUN_SETTINGS_REJECTED_FAULT_PREFIX, workflow_run_settings_rejection_reason_schema,
    };

    /// vitest `toMatchObject`: every key of `expected` is present in `actual` with a matching
    /// value; arrays match element by element with the same length.
    fn assert_matches(actual: &Value, expected: &Value) {
        match (actual, expected) {
            (Value::Object(actual_map), Value::Object(expected_map)) => {
                for (key, value) in expected_map {
                    let Some(found) = actual_map.get(key) else {
                        panic!("missing key {key} in {actual}");
                    };
                    assert_matches(found, value);
                }
            }
            (Value::Array(actual_items), Value::Array(expected_items)) => {
                assert_eq!(
                    actual_items.len(),
                    expected_items.len(),
                    "{actual} vs {expected}"
                );
                for (found, value) in actual_items.iter().zip(expected_items) {
                    assert_matches(found, value);
                }
            }
            _ => assert_eq!(actual, expected),
        }
    }

    fn payload_schema(command_type: CommandType) -> Schema {
        command_payload_schema(command_type)
    }

    fn envelope_with(fields: Value) -> Value {
        let mut base = json!({"clientId": "client-1", "sessionId": "s-1", "issuedAt": 1000});
        for (key, value) in fields.as_object().expect("fields").clone() {
            base[key.as_str()] = value;
        }
        base
    }

    #[test]
    fn only_history_rename_and_delete_start_without_a_model() {
        let types: Vec<CommandType> = CommandType::ALL
            .iter()
            .copied()
            .filter(|command_type| is_session_history_management_command(*command_type))
            .collect();
        assert_eq!(
            types,
            [CommandType::RenameSession, CommandType::DeleteSession]
        );
    }

    #[test]
    fn parses_a_valid_send_text_envelope() {
        let result = parse_command_envelope(&envelope_with(json!({
            "commandId": "018f0000-0000-7000-8000-000000000001", "type": "sendText",
            "payload": {"text": "帮我重构"}
        })))
        .expect("valid");
        assert_eq!(result.type_, CommandType::SendText);
        assert_eq!(result.payload, json!({"text": "帮我重构"}));
    }

    #[test]
    fn keeps_model_selection_and_mode_in_send_text() {
        let model_selection = model_selection_schema()
            .parse(&json!({"providerId": "deepseek", "modelId": "deepseek-v4",
                "options": {"reasoningLevel": "high"}}))
            .expect("selection");
        let payload = payload_schema(CommandType::SendText)
            .parse(&json!({"text": "使用这次提交选择的模型",
                "modelSelection": model_selection, "mode": "build"}))
            .expect("payload");
        assert_matches(
            &payload,
            &json!({"modelSelection": model_selection, "mode": "build"}),
        );
    }

    #[test]
    fn strict_highspeed_metadata_on_send_text() {
        let meta = json!({"schemaVersion": 1, "cardId": "hsc-1", "taskId": "task-1",
            "provider": "zai", "model": "glm-5", "issuedAt": 1000, "expiresAt": 10000});
        let schema = payload_schema(CommandType::SendText);
        assert_eq!(
            schema
                .parse(&json!({"text": "accelerate", "highspeedMeta": meta}))
                .expect("valid"),
            json!({"text": "accelerate", "highspeedMeta": meta})
        );
        let mut forged = meta.clone();
        forged["runtimeApiKey"] = json!("must-not-persist");
        assert!(
            schema
                .parse(&json!({"text": "invalid", "highspeedMeta": forged}))
                .is_err()
        );
    }

    #[test]
    fn strict_shared_context_references() {
        let schema = payload_schema(CommandType::SendText);
        let payload = schema
            .parse(&json!({"text": "请继续这个分享里的工作",
                "context_refs": [{"kind": "shared_context_import", "context_id": "context-1"}]}))
            .expect("valid");
        assert_eq!(
            payload["context_refs"],
            json!([{"kind": "shared_context_import", "context_id": "context-1"}])
        );
        for refs in [
            json!([{"kind": "shared_context_import", "context_id": ""}]),
            json!([{"kind": "other", "context_id": "context-1"}]),
        ] {
            assert!(
                !schema
                    .safe_parse(&json!({"text": "invalid", "context_refs": refs}))
                    .success
            );
        }
    }

    #[test]
    fn discard_shared_context() {
        let schema = payload_schema(CommandType::DiscardSharedContext);
        assert_eq!(
            schema
                .parse(&json!({"contextId": "context-1"}))
                .expect("valid"),
            json!({"contextId": "context-1"})
        );
        assert!(!schema.safe_parse(&json!({"contextId": ""})).success);
    }

    #[test]
    fn one_message_delivery_override() {
        let schema = payload_schema(CommandType::SendText);
        for (text, delivery) in [
            ("preempt current turn", "startNow"),
            ("opposite follow-up", "guide"),
            ("opposite follow-up", "queue"),
        ] {
            let input = json!({"text": text, "requestedDelivery": delivery});
            assert_eq!(schema.parse(&input).expect("valid"), input);
        }
    }

    #[test]
    fn bot_delivery_target_on_send_text() {
        let schema = payload_schema(CommandType::SendText);
        let target = json!({"provider": "feishu", "botId": "bot-feishu",
            "providerUserId": "chat-1", "chatType": "group"});
        let payload = schema
            .parse(&json!({"text": "创建一个定时任务", "botDeliveryTarget": target}))
            .expect("valid");
        assert_eq!(payload["botDeliveryTarget"], target);
        for bad in [
            json!({"provider": "telegram", "botId": "bot-telegram", "providerUserId": "chat-1",
                "chatType": "private"}),
            json!({"provider": "weixin", "botId": "bot-weixin", "providerUserId": "chat-1",
                "chatType": "private", "providerMessageId": "must-not-persist"}),
        ] {
            assert!(
                !schema
                    .safe_parse(&json!({"text": "invalid", "botDeliveryTarget": bad}))
                    .success
            );
        }
    }

    #[test]
    fn off_peak_attribution_is_turn_scoped() {
        let schema = payload_schema(CommandType::SendText);
        assert_eq!(
            schema
                .parse(&json!({"text": "resume", "offPeakTaskId": "offpeak-1",
                    "offPeakRunType": "resume", "toolDisallowlist": ["CronCreate"],
                    "futureAdditiveField": "ignored-by-current-cli"}))
                .expect("valid"),
            json!({"text": "resume", "offPeakTaskId": "offpeak-1", "offPeakRunType": "resume",
                "toolDisallowlist": ["CronCreate"]})
        );
        assert!(
            schema
                .parse(&json!({"text": "invalid", "offPeakRunType": "init"}))
                .is_err()
        );
        assert!(
            schema
                .parse(&json!({"text": "invalid", "automationId": "automation-1",
                    "offPeakTaskId": "offpeak-1"}))
                .is_err()
        );
    }

    #[test]
    fn execution_scoped_model_context_stays_narrow() {
        let expected = json!({
            "text": "run with an execution-scoped model",
            "modelSelection": {"providerId": "account:zai-offpeak-idle-plan", "modelId": "GLM-5.2"},
            "modelExecution": {
                "memoryExtraction": "skip", "selectionScope": "execution",
                "requestAuth": {"apiKey": "request-key",
                    "headers": {"X-Off-Peak-Ticket-ID": "ticket-1"}},
                "subagents": {"foregroundModel": "submission", "background": "deny"}
            }
        });
        let mut input = expected.clone();
        input["turnRuntimeModel"] =
            json!({"provider": {"api": {"baseUrl": "https://must-not-cross-the-wire.example"}}});
        assert_eq!(
            payload_schema(CommandType::SendText)
                .parse(&input)
                .expect("valid"),
            expected
        );
    }

    #[test]
    fn only_the_explicit_memory_extraction_skip() {
        assert!(
            !payload_schema(CommandType::SendText)
                .safe_parse(&json!({"text": "invalid Memory policy",
                    "modelSelection": {"providerId": "offpeak", "modelId": "model"},
                    "modelExecution": {"memoryExtraction": "disabled",
                        "selectionScope": "execution"}}))
                .success
        );
    }

    #[test]
    fn rejects_static_provider_facts_in_execution_context() {
        assert!(
            !payload_schema(CommandType::SendText)
                .safe_parse(&json!({"text": "invalid execution context",
                    "modelSelection": {"providerId": "account:zai-offpeak-idle-plan",
                        "modelId": "GLM-5.2"},
                    "modelExecution": {"selectionScope": "execution",
                        "endpoint": "https://must-not-cross-the-wire.example"}}))
                .success
        );
    }

    #[test]
    fn row_commands_use_wire_v3_targets_and_epoch_cas() {
        assert_eq!(V4_WIRE_PROTOCOL_VERSION, 3);
        assert!(
            !hello_message_schema()
                .safe_parse(&json!({"kind": "hello", "protocolVersion": 2,
                    "connectionId": "connection-1", "clientMode": "desktop-continuous",
                    "deliveryProfile": "continuous", "serverTime": 1000,
                    "capabilities": {"nativeDialogs": true, "localTerminal": true,
                        "binaryFrames": true, "compression": "none"},
                    "auth": {}}))
                .success
        );
        let target = json!({"rowId": 12, "entityId": "message-user-12"});
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-edit-v3",
                "baseRevision": 7, "baseLogEpoch": "epoch-7", "type": "editUserQuery",
                "payload": {"target": target, "newText": "edited"}})))
            .is_ok()
        );
        for invalid in [
            json!({"commandId": "cmd-edit-old-row", "baseRevision": 7, "baseLogEpoch": "epoch-7",
                "type": "editUserQuery", "payload": {"targetRowId": 12, "newText": "edited"}}),
            json!({"commandId": "cmd-edit-no-epoch", "baseRevision": 7, "type": "editUserQuery",
                "payload": {"target": target, "newText": "edited"}}),
        ] {
            assert!(parse_command_envelope(&envelope_with(invalid)).is_err());
        }
    }

    fn rerun_payload(command_type: &str, extra: Value) -> Value {
        let mut payload = if command_type == "editUserQuery" {
            json!({"target": {"rowId": 12, "entityId": "message-user-12"}, "newText": "edited"})
        } else {
            json!({"queueItemId": "queue-1"})
        };
        for (key, value) in extra.as_object().expect("extra").clone() {
            payload[key.as_str()] = value;
        }
        payload
    }

    #[test]
    fn explicit_reruns_accept_a_refreshed_highspeed_model() {
        let highspeed_meta = json!({"schemaVersion": 1, "cardId": "hsc-edit", "taskId": "s-1",
            "provider": "builtin:bigmodel-coding-plan", "model": "GLM-5.3", "issuedAt": 1000,
            "expiresAt": 60000});
        let model_selection =
            json!({"providerId": "account:bigmodel-highspeed-card", "modelId": "GLM-5.3"});
        let model_execution = json!({
            "selectionScope": "execution",
            "requestAuth": {"apiKey": "card-jwt", "headers": {"X-Highspeed-Card-ID": "hsc-edit"}},
            "selectionFallback": {
                "providerId": "account:bigmodel-highspeed-card",
                "rules": [{"reason": "highspeed_card_expired", "providerErrorCode": "3402"},
                    {"reason": "highspeed_request_failed"}],
                "target": {"providerId": "account:bigmodel-team-coding-plan", "modelId": "GLM-5.3"}
            }
        });
        let extra = json!({"highspeedMeta": highspeed_meta, "modelSelection": model_selection,
            "modelExecution": model_execution});
        for command_type in ["editUserQuery", "sendQueuedNow"] {
            let result = parse_command_envelope(&envelope_with(json!({
                "commandId": format!("cmd-{command_type}"), "baseRevision": 7,
                "baseLogEpoch": "epoch-7", "type": command_type,
                "payload": rerun_payload(command_type, extra.clone())
            })))
            .expect("valid rerun");
            assert_matches(&result.payload, &extra);
        }
    }

    #[test]
    fn reruns_reject_model_execution_without_selection() {
        for command_type in ["editUserQuery", "sendQueuedNow"] {
            let result = parse_command_envelope(&envelope_with(json!({
                "commandId": format!("cmd-{command_type}-orphan-execution"),
                "baseRevision": 7, "baseLogEpoch": "epoch-7", "type": command_type,
                "payload": rerun_payload(command_type,
                    json!({"modelExecution": {"selectionScope": "execution"}}))
            })));
            assert!(result.is_err(), "{command_type}");
        }
    }

    #[test]
    fn create_session_first_input_submission() {
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-create-submission",
                "sessionId": null, "type": "createSession",
                "payload": {"workspaceId": "ws-1", "firstInput": {"text": "hello",
                    "modelSelection": {"providerId": "provider-a", "modelId": "model-a",
                        "options": {"reasoningLevel": "high"}},
                    "mode": "plan"}}})))
            .is_ok()
        );
    }

    #[test]
    fn create_session_mcp_runtime_configuration() {
        let result = parse_command_envelope(&envelope_with(json!({"commandId": "cmd-create-mcp",
            "sessionId": null, "type": "createSession",
            "payload": {"workspaceId": "ws-1", "mcpServers": [{"name": "docs",
                "command": "node", "args": ["server.js"],
                "env": [{"name": "TOKEN", "value": "secret-ref"}]}]}})))
        .expect("valid");
        assert_matches(
            &result.payload,
            &json!({"mcpServers": [{"name": "docs", "command": "node"}]}),
        );
    }

    #[test]
    fn side_session_first_input_model_selection() {
        let model_selection = json!({"providerId": "account:bigmodel-start-plan",
            "modelId": "glm-5", "options": {"reasoningLevel": "high"}});
        let command = |payload: Value| {
            json!({"commandId": "side-model", "clientId": "c", "sessionId": "parent",
                "type": "createSelectionSideSession", "issuedAt": 1, "payload": payload})
        };
        let payload = json!({"firstInput": {"text": "hello", "modelSelection": model_selection}});
        let result = parse_command_envelope(&command(payload.clone())).expect("valid");
        assert_eq!(result.payload, payload);
        assert!(
            parse_command_envelope(&command(
                json!({"firstInput": {"text": "hello", "modelSelection": {"providerId": ""}}})
            ))
            .is_err()
        );
    }

    #[test]
    fn non_cas_side_session_and_its_ack() {
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-selection-side-1",
                "sessionId": "parent-1", "type": "createSelectionSideSession", "payload": {}})))
            .is_ok()
        );
        let ack = command_ack_schema()
            .parse(
                &json!({"commandId": "cmd-selection-side-1", "status": "accepted",
                "revisionAtDecision": 7,
                "result": {"type": "createSelectionSideSession", "sessionId": "child-1"}}),
            )
            .expect("ack");
        assert_eq!(
            ack["result"],
            json!({"type": "createSelectionSideSession", "sessionId": "child-1"})
        );
    }

    #[test]
    fn omitted_create_session_mode_stays_absent() {
        let payload = json!({"workspaceId": "ws-1", "config": {"provider": "default-deepseek",
            "model": "deepseek-v4-flash", "thought": "max", "followupMode": "queue"}});
        let result = parse_command_envelope(&envelope_with(json!({
            "commandId": "cmd-create-config-no-mode", "sessionId": null,
            "type": "createSession", "payload": payload
        })))
        .expect("valid");
        assert_eq!(result.payload, payload);
    }

    #[test]
    fn create_and_switch_drop_the_host_runtime_model() {
        let runtime_model = json!({"revision": "model-runtime:test", "generatedAt": 1,
            "model": {"providerId": "legacy", "modelId": "model"},
            "provider": {"providerId": "legacy", "kind": "anthropic",
                "apiFormat": "anthropic-messages", "baseURL": "https://example.com",
                "models": [{"modelId": "model"}]}});
        let create = payload_schema(CommandType::CreateSession)
            .parse(&json!({"workspaceId": "ws-1", "runtimeModel": runtime_model}))
            .expect("create");
        let change = payload_schema(CommandType::SwitchModelConfig)
            .parse(
                &json!({"provider": "legacy", "model": "model", "thought": "high",
                "runtimeModel": runtime_model}),
            )
            .expect("change");
        assert!(create.get("runtimeModel").is_none());
        assert!(change.get("runtimeModel").is_none());
    }

    #[test]
    fn no_legacy_rewind_but_workspace_apply_file_rewind() {
        assert!(!CommandType::VALUES.contains(&"rewind"));
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-file-rewind-1",
                "baseRevision": 7, "baseLogEpoch": "epoch-7", "type": "applyFileRewind",
                "payload": {"target": {"rowId": 12, "entityId": "turn-12"}}})))
            .is_ok()
        );
    }

    #[test]
    fn create_session_strips_fork_of() {
        let parsed = payload_schema(CommandType::CreateSession)
            .parse(&json!({"workspaceId": "ws-1", "forkOf": "s-0"}))
            .expect("valid");
        assert!(parsed.get("forkOf").is_none());
    }

    #[test]
    fn cas_command_set_matches_the_spec_table() {
        let mut actual: Vec<&str> = COMMANDS_REQUIRING_BASE_REVISION
            .iter()
            .map(|command_type| command_type.as_str())
            .collect();
        actual.sort_unstable();
        let mut expected = vec![
            "deleteQueueItem",
            "editQueueItem",
            "editUserQuery",
            "applyFileRewind",
            "forkAssistant",
            "pauseGoal",
            "reorderQueueItem",
            "resumeGoal",
            "retryTurn",
            "sendQueuedNow",
            "setAssistantFeedback",
            "setAutoDrain",
            "setFollowupMode",
            "switchCollaborationMode",
            "switchModelConfig",
        ];
        expected.sort_unstable();
        assert_eq!(actual, expected);
    }

    #[test]
    fn persisted_highspeed_completion_metrics() {
        assert!(
            parse_command_envelope(&json!({"commandId": "cmd-highspeed-metrics",
                "clientId": "desktop-1", "sessionId": "s-1", "baseLogEpoch": "epoch-1",
                "type": "setHighspeedMetrics",
                "payload": {"target": {"rowId": 8, "entityId": "user-1"}, "regularTps": 73,
                    "outputTokens": 120_000, "durationMs": 881_000, "highspeedTps": 90,
                    "savedDurationMs": 762_836},
                "issuedAt": 1000}))
            .is_ok()
        );
    }

    #[test]
    fn switch_collaboration_mode_with_cas() {
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-mode-1",
                "baseRevision": 3, "baseLogEpoch": "epoch-3",
                "type": "switchCollaborationMode", "payload": {"mode": "plan"}})))
            .is_ok()
        );
    }

    #[test]
    fn resolve_interaction_action_content_and_legacy_answers() {
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-ri-1",
                "type": "resolveInteraction",
                "payload": {"interactionId": "req-1", "answer": {"optionId": "allowOnce"}}})))
            .is_ok()
        );
        let payload = json!({"interactionId": "req-2", "answer": {"action": "accept",
            "content": {"answers": {"要哪种？": "B"}, "annotations": {}}}});
        let extended = parse_command_envelope(&envelope_with(json!({"commandId": "cmd-ri-2",
            "type": "resolveInteraction", "payload": payload})))
        .expect("valid");
        assert_eq!(extended.payload, payload);
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-ri-3",
                "type": "resolveInteraction",
                "payload": {"interactionId": "req-3", "answer": {"action": "maybe"}}})))
            .is_err()
        );
    }

    #[test]
    fn free_text_answer_shape_stays_compatible() {
        let schema = payload_schema(CommandType::ResolveInteraction);
        assert!(
            schema
                .safe_parse(&json!({"interactionId": "permission-1",
                    "answer": {"optionId": "deny", "freeText": "请改用只读方案"}}))
                .success
        );
        assert!(
            schema
                .safe_parse(&json!({"interactionId": "user-input-2",
                    "answer": {"freeText": "x".repeat(4097)}}))
                .success
        );
    }

    #[test]
    fn workspace_hook_review_commands() {
        let target = json!({"sessionId": "s-1", "taskId": "task-1", "runId": "run-1",
            "workspaceIdentity": "workspace:1", "bundleDigest": "a".repeat(64),
            "reviewFlowId": "flow-1", "generation": 1, "interactionId": "interaction-1"});
        let with_target = |extra: Value| {
            let mut payload = target.clone();
            for (key, value) in extra.as_object().expect("extra").clone() {
                payload[key.as_str()] = value;
            }
            payload
        };
        let cases = [
            (
                "respondWorkspaceHookReview",
                with_target(json!({"decision":
                {"action": "trust_selected", "reviewItemIds": ["item-1"]}})),
            ),
            (
                "toggleWorkspaceHookReviewItem",
                with_target(json!({"reviewItemId": "item-1", "enabled": false})),
            ),
            (
                "revokeWorkspaceHookTrust",
                with_target(json!({"reviewItemIds": ["item-1"]})),
            ),
        ];
        for (command_type, payload) in cases {
            assert!(
                parse_command_envelope(&envelope_with(json!({
                    "commandId": format!("cmd-{command_type}"), "type": command_type,
                    "payload": payload
                })))
                .is_ok(),
                "{command_type}"
            );
        }
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-revoke-current",
                "type": "revokeWorkspaceHookTrust",
                "payload": {"sessionId": "s-1", "workspaceIdentity": "workspace:1",
                    "bundleDigest": "a".repeat(64), "hookDeclarationDigests": ["b".repeat(64)]}})))
            .is_ok()
        );
        let mut bad = with_target(json!({"decision":
            {"action": "trust_selected", "reviewItemIds": ["item-1"]}}));
        bad["bundleDigest"] = json!("not-a-digest");
        assert!(
            parse_command_envelope(&envelope_with(json!({"commandId": "cmd-hook-bad",
                "type": "respondWorkspaceHookReview", "payload": bad})))
            .is_err()
        );
    }

    #[test]
    fn ack_statuses_include_noop() {
        let ack = command_ack_schema()
            .parse(&json!({"commandId": "cmd-3", "status": "noop",
                "reasonCode": "proto.alreadyResolved", "revisionAtDecision": 42,
                "result": {"type": "resolveInteraction",
                    "resolvedBy": {"clientId": "other-client", "optionId": "allow"}}}))
            .expect("ack");
        assert_eq!(ack["status"], json!("noop"));
    }

    #[test]
    fn restart_input_disposition() {
        let ack = command_ack_schema()
            .parse(
                &json!({"commandId": "cmd-discarded-queue", "status": "failed",
                "reasonCode": "fault.command.inputDiscardedOnRestart", "revisionAtDecision": 42,
                "result": {"type": "inputDisposition", "delivery": "queue"}}),
            )
            .expect("ack");
        assert_eq!(
            ack["result"],
            json!({"type": "inputDisposition", "delivery": "queue"})
        );
    }

    #[test]
    fn apply_file_rewind_ack_result() {
        let ack = command_ack_schema()
            .parse(
                &json!({"commandId": "cmd-file-rewind-2", "status": "accepted",
                "revisionAtDecision": 8,
                "result": {"type": "applyFileRewind", "applied": true,
                    "response": "Rewound 1 file from summary checkpoints.",
                    "preview": {"canApply": true, "safeFiles": [{"path": "/work/src/demo.ts",
                        "action": "restore", "operationCount": 1, "toolNames": ["Write"]}],
                        "unsafeFiles": [], "ignoredFiles": []}}}),
            )
            .expect("ack");
        assert_eq!(ack["result"]["type"], json!("applyFileRewind"));
    }

    #[test]
    fn edit_ack_disposition_and_destination() {
        for (disposition, session) in [("rewind", "s-1"), ("fork", "s-child")] {
            let result = json!({"type": "editUserQuery", "disposition": disposition,
                "sessionId": session});
            let ack = command_ack_schema()
                .parse(&json!({"commandId": format!("cmd-edit-{disposition}"),
                    "status": "accepted", "revisionAtDecision": 8, "result": result}))
                .expect("ack");
            assert_eq!(ack["result"], result);
        }
    }

    #[test]
    fn start_saved_workflow_payloads() {
        assert!(
            parse_command_envelope(&envelope_with(json!({
                "commandId": "018f0000-0000-7000-8000-0000000000aa", "sessionId": "s-empty",
                "type": "startSavedWorkflow",
                "payload": {"name": "deep-research", "scope": "global",
                    "args": {"topic": "x", "depth": 2}}
            })))
            .is_ok()
        );
        let schema = payload_schema(CommandType::StartSavedWorkflow);
        assert_eq!(
            schema.parse(&json!({"name": "cleanup"})).expect("valid"),
            json!({"name": "cleanup"})
        );
        assert!(!schema.safe_parse(&json!({"name": ""})).success);
        assert!(
            !schema
                .safe_parse(&json!({"name": "x", "scope": "team"}))
                .success
        );
    }

    #[test]
    fn start_saved_workflow_accepted_result() {
        let result = json!({"type": "startSavedWorkflow", "runId": "run-123",
            "toolCallId": "launch-abc"});
        let ack = command_ack_schema()
            .parse(
                &json!({"commandId": "cmd-start-saved", "status": "accepted",
                "revisionAtDecision": 0, "result": result}),
            )
            .expect("ack");
        assert_eq!(ack["result"], result);
        assert!(
            !command_result_schema()
                .safe_parse(&json!({"type": "startSavedWorkflow", "runId": "",
                    "toolCallId": "x"}))
                .success
        );
    }

    #[test]
    fn saved_workflow_rejection_vocabulary() {
        assert_eq!(
            SAVED_WORKFLOW_START_REJECTED_FAULT_PREFIX,
            "fault.command.savedWorkflowStartRejected."
        );
        assert_eq!(
            saved_workflow_start_rejection_reason_schema().enum_values(),
            Some(
                &[
                    "invalid_name",
                    "not_found",
                    "invalid_args",
                    "compile_failed",
                    "session_busy",
                    "start_failed",
                ]
                .map(String::from)[..]
            )
        );
    }

    #[test]
    fn amend_workflow_run_settings_tri_state() {
        assert!(
            parse_command_envelope(&envelope_with(json!({
                "commandId": "018f0000-0000-7000-8000-0000000000ab",
                "type": "amendWorkflowRunSettings",
                "payload": {"workId": "run-a", "subagentModel": "zhipu/glm-5.3-flash$high",
                    "maxConcurrency": 4}
            })))
            .is_ok()
        );
        let schema = payload_schema(CommandType::AmendWorkflowRunSettings);
        assert_eq!(
            schema.parse(&json!({"workId": "run-a"})).expect("valid"),
            json!({"workId": "run-a"})
        );
        let nulls = json!({"workId": "run-a", "subagentModel": null, "maxConcurrency": null});
        assert_eq!(schema.parse(&nulls).expect("valid"), nulls);
        for bad in [
            json!({"workId": "run-a", "maxConcurrency": 0}),
            json!({"workId": "run-a", "maxConcurrency": 2.5}),
            json!({"workId": "run-a", "subagentModel": ""}),
        ] {
            assert!(!schema.safe_parse(&bad).success, "{bad}");
        }
    }

    #[test]
    fn amend_workflow_run_settings_result_and_vocabulary() {
        let result = json!({"type": "amendWorkflowRunSettings", "runId": "run-b",
            "toolCallId": "settings-abc", "supersededRunId": "run-a"});
        let ack = command_ack_schema()
            .parse(&json!({"commandId": "cmd-settings", "status": "accepted",
                "revisionAtDecision": 0, "result": result}))
            .expect("ack");
        assert_eq!(ack["result"], result);
        assert!(
            !command_result_schema()
                .safe_parse(
                    &json!({"type": "amendWorkflowRunSettings", "runId": "run-b",
                    "toolCallId": ""})
                )
                .success
        );
        assert_eq!(
            workflow_run_settings_rejection_reason_schema().enum_values(),
            Some(
                &[
                    "not_found",
                    "not_configurable",
                    "unchanged",
                    "script_missing",
                    "model_unavailable",
                    "compile_failed",
                    "missing_boundaries",
                    "start_failed",
                ]
                .map(String::from)[..]
            )
        );
        assert_eq!(
            format!("{WORKFLOW_RUN_SETTINGS_REJECTED_FAULT_PREFIX}unchanged"),
            "fault.command.workflowRunSettingsRejected.unchanged"
        );
    }
}
