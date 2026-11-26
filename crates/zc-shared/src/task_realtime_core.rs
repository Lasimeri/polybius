//! Port of `packages/shared/src/task-realtime-core.ts`: the run-time schemas of the task realtime
//! transport and `resolveWorkspaceKey`.
//!
//! A product of the re-home migration (preparing the removal of the old protocol tree). This
//! file holds the run-time zod schemas of the task realtime transport that the surviving stack
//! still consumes (the external relay payload validation of validation.ts) and
//! `resolveWorkspaceKey`. task-realtime.ts keeps the compatibility interfaces of the old
//! protocol; the matching run-time schemas are defined here.
//!
//! Differences from the TypeScript: the schemas the module keeps private are private functions;
//! the inferred types are not exported by this module (they are the interfaces of
//! task-realtime.ts), so there are no structs here.

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_schema::{
    IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, discriminated_union, enum_, literal,
    number, object, record, string, unknown,
};

use crate::zcode_agent_policy::legacy_zcode_provider_schema;
use crate::zcode_protocol_legacy_types::zcode_permission_response_schema;
use crate::zcode_protocol_v4::snapshot::error_attribution_schema;
use crate::zcode_protocol_v4::workspace_hook_review::workspace_hook_review_decision_schema;
use crate::zcode_task_mode_schema::ZCODE_TASK_MODES;

fn non_empty_string() -> Schema {
    string().trim().min(1)
}

/// The task modes of the realtime schema (`satisfies readonly ZCodeTaskMode[]`).
fn zcode_task_mode_realtime_values() -> Vec<&'static str> {
    ZCODE_TASK_MODES.iter().map(|mode| mode.as_str()).collect()
}

/// The migration sources of the realtime schema (`satisfies readonly
/// ZCodeTaskMigrationSource[]`).
const ZCODE_TASK_MIGRATION_SOURCE_REALTIME_VALUES: [&str; 1] = ["claudeCode"];

fn zcode_task_change_summary_realtime_schema() -> Schema {
    object([
        ("fileCount", number().int().nonnegative()),
        ("added", number().int().nonnegative()),
        ("removed", number().int().nonnegative()),
        (
            "files",
            array(
                object([
                    ("path", string()),
                    ("added", number().int().nonnegative()),
                    ("removed", number().int().nonnegative()),
                    ("writeCount", number().int().positive()),
                    ("lastTurnIndex", number().int().nonnegative()),
                ])
                .strict(),
            ),
        ),
    ])
    .strict()
}

fn task_meta_realtime_schema() -> Schema {
    object([
        ("taskId", non_empty_string()),
        ("traceId", non_empty_string()),
        ("title", string()),
        ("titleOverridden", boolean().optional()),
        ("workspacePath", non_empty_string()),
        ("workspaceIdentity", non_empty_string().optional()),
        ("createdAt", number().int().nonnegative()),
        ("updatedAt", number().int().nonnegative()),
        // The run-time schema of realtime delivery used to loosen mode to string, so the type
        // inferred from the schema could not return to ZCodeTaskMeta and the host typecheck did
        // not cover this path.
        ("mode", enum_(&zcode_task_mode_realtime_values())),
        ("model", string().optional()),
        ("runtimeEpoch", number().int().nonnegative().optional()),
        // A relay payload may be projected by an older desktop; historical provider values are
        // normalized to glm here.
        ("provider", legacy_zcode_provider_schema().optional()),
        (
            "migrationSource",
            enum_(&ZCODE_TASK_MIGRATION_SOURCE_REALTIME_VALUES).optional(),
        ),
        ("forkedFromTaskId", non_empty_string().optional()),
        ("unreadAt", number().int().nonnegative().optional()),
        (
            "status",
            enum_(&["running", "completed", "error"]).optional(),
        ),
        (
            "lastError",
            object([
                ("code", string().optional()),
                ("message", string().min(1)),
                ("traceId", non_empty_string().optional()),
                ("taskId", non_empty_string().optional()),
                // The old realtime schema silently stripped lastError.attribution, so the
                // attribution of the phone's replayable task meta disagreed with the desktop
                // snapshot; the shared schema keeps the wire constraint the same.
                ("attribution", error_attribution_schema().optional()),
            ])
            .optional(),
        ),
        (
            "changeSummary",
            zcode_task_change_summary_realtime_schema().optional(),
        ),
    ])
}

/// `resolveWorkspaceKey`: the trimmed workspace identity, else the workspace path.
pub fn resolve_workspace_key(workspace_path: &str, workspace_identity: Option<&str>) -> String {
    match workspace_identity.map(|identity| identity.trim_matches(is_js_whitespace)) {
        Some(identity) if !identity.is_empty() => identity.to_string(),
        _ => workspace_path.to_string(),
    }
}

/// `taskRealtimeReasonSchema`.
pub fn task_realtime_reason_schema() -> Schema {
    enum_(&[
        "task_created",
        "user_message_saved",
        "assistant_message_saved",
        "task_status_changed",
        "task_meta_changed",
        // Pure configuration changes such as switching models get a reason of their own, so they
        // are not taken for an ownership-related meta change that refreshes the whole list.
        "task_model_changed",
        // Title updates (first message / automatic title) are unrelated to ownership and
        // frequent; a reason of their own avoids a global membership refetch.
        "task_title_changed",
        "task_pinned",
        "task_unpinned",
        "task_archived",
        "task_unarchived",
        "task_deleted",
        "stream_mirror_gap",
        "stream_mirror_owner_lost",
    ])
}

/// `taskRealtimeDeliveryPurposeSchema`.
pub fn task_realtime_delivery_purpose_schema() -> Schema {
    enum_(&["observer", "relay_owner"])
}

/// `taskRealtimeHostDeliveryKindSchema`.
pub fn task_realtime_host_delivery_kind_schema() -> Schema {
    enum_(&["desktop_window", "relay_bridge"])
}

fn task_realtime_envelope_schema() -> Schema {
    object([
        ("eventId", non_empty_string()),
        ("workspacePath", non_empty_string()),
        ("workspaceIdentity", non_empty_string().optional()),
        ("workspaceKey", non_empty_string()),
        ("traceId", non_empty_string()),
        ("createdAt", number().int().nonnegative()),
    ])
    .strict()
}

fn task_stream_watermark_schema() -> Schema {
    object([
        ("runId", non_empty_string()),
        ("opSeq", number().int().nonnegative()),
    ])
    .strict()
}

fn task_realtime_invalidation_base_event_schema() -> Schema {
    task_realtime_envelope_schema()
        .extend([
            ("reason", task_realtime_reason_schema()),
            ("streamWatermark", task_stream_watermark_schema().optional()),
        ])
        .strict()
}

fn custom_issue(path: &str, message: &str) -> IssueSpec {
    IssueSpec::custom(message).path(vec![PathSegment::Key(path.to_string())])
}

fn add_workspace_key_issue(context: &mut RefineCtx, event: &Value) {
    let workspace_path = event
        .get("workspacePath")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let workspace_identity = event.get("workspaceIdentity").and_then(Value::as_str);
    let expected_workspace_key = resolve_workspace_key(workspace_path, workspace_identity);
    if event.get("workspaceKey").and_then(Value::as_str) != Some(expected_workspace_key.as_str()) {
        context.add_issue(custom_issue(
            "workspaceKey",
            "workspaceKey must match workspaceIdentity fallback rule",
        ));
    }
}

fn add_run_id_trace_id_issue(context: &mut RefineCtx, target: &Value) {
    if target.get("runId") != target.get("traceId") {
        context.add_issue(custom_issue("runId", "runId must match traceId"));
    }
}

/// `taskSnapshotInvalidatedEventSchema`.
pub fn task_snapshot_invalidated_event_schema() -> Schema {
    task_realtime_invalidation_base_event_schema()
        .extend([
            ("type", literal("task_snapshot_invalidated")),
            ("taskId", non_empty_string()),
        ])
        .strict()
}

/// `workspaceTaskListInvalidatedEventSchema`.
pub fn workspace_task_list_invalidated_event_schema() -> Schema {
    task_realtime_invalidation_base_event_schema()
        .extend([
            ("type", literal("workspace_task_list_invalidated")),
            ("taskId", non_empty_string().optional()),
            ("taskMeta", task_meta_realtime_schema().optional()),
        ])
        .strict()
}

fn attachment(kind: &str, fields: Vec<(&'static str, Schema)>) -> Schema {
    let mut shape: Vec<(&'static str, Schema)> = vec![
        ("kind", literal(kind)),
        ("filename", string()),
        ("mimeType", string()),
    ];
    shape.extend(fields);
    object(shape).strict()
}

fn zcode_prompt_attachment_schema() -> Schema {
    let size = || number().int().nonnegative();
    discriminated_union(
        "kind",
        vec![
            attachment(
                "image",
                vec![
                    ("sizeBytes", size().optional()),
                    ("dataBase64", string().optional()),
                    ("localPath", string().optional()),
                ],
            ),
            attachment(
                "audio",
                vec![
                    ("dataBase64", string().optional()),
                    ("localPath", string().optional()),
                ],
            ),
            // When the video attachment kind was added the replayable schema was not updated,
            // and the phone remote rejected valid attachments.
            attachment(
                "video",
                vec![
                    ("sizeBytes", size().optional()),
                    ("dataBase64", string().optional()),
                    ("localPath", string().optional()),
                ],
            ),
            attachment(
                "pdf",
                vec![
                    ("sizeBytes", size().optional()),
                    ("dataBase64", string().optional()),
                    ("localPath", string().optional()),
                ],
            ),
            attachment(
                "file",
                vec![
                    ("sizeBytes", size()),
                    ("dataBase64", string().optional()),
                    ("textContent", string().optional()),
                    ("localPath", string().optional()),
                ],
            ),
        ],
    )
}

fn task_stream_mirrorable_event_schema() -> Schema {
    object([
        ("type", non_empty_string()),
        ("taskId", non_empty_string()),
        ("traceId", non_empty_string()),
    ])
    .passthrough()
}

fn task_stream_mirror_user_message_publish_op_schema() -> Schema {
    object([
        ("kind", literal("user_message")),
        ("messageId", non_empty_string()),
        ("content", string()),
        (
            "attachments",
            array(zcode_prompt_attachment_schema()).optional(),
        ),
        ("timestamp", number().finite()),
    ])
    .strict()
}

fn task_stream_mirror_stream_event_publish_op_schema() -> Schema {
    object([
        ("kind", literal("stream_event")),
        ("event", task_stream_mirrorable_event_schema()),
    ])
    .strict()
}

/// `taskStreamMirrorPublishOpSchema`.
pub fn task_stream_mirror_publish_op_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            task_stream_mirror_user_message_publish_op_schema(),
            task_stream_mirror_stream_event_publish_op_schema(),
        ],
    )
}

/// `taskStreamMirrorOpSchema`.
pub fn task_stream_mirror_op_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            task_stream_mirror_user_message_publish_op_schema()
                .extend([("seq", number().int().positive())])
                .strict(),
            task_stream_mirror_stream_event_publish_op_schema()
                .extend([("seq", number().int().positive())])
                .strict(),
        ],
    )
}

fn task_stream_mirror_target_raw_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string()),
        ("workspaceIdentity", non_empty_string().optional()),
        ("workspaceKey", non_empty_string()),
        ("taskId", non_empty_string()),
        ("runId", non_empty_string()),
        ("traceId", non_empty_string()),
        ("ownerClientId", non_empty_string().optional()),
        ("ownerDeviceLabel", non_empty_string().optional()),
    ])
    .strict()
}

/// `taskStreamMirrorTargetSchema`.
pub fn task_stream_mirror_target_schema() -> Schema {
    task_stream_mirror_target_raw_schema().super_refine(|target, context| {
        add_workspace_key_issue(context, target);
        add_run_id_trace_id_issue(context, target);
    })
}

fn task_stream_mirror_batch_event_raw_schema() -> Schema {
    task_realtime_envelope_schema()
        .extend([
            ("type", literal("task_stream_mirror_batch")),
            ("taskId", non_empty_string()),
            ("runId", non_empty_string()),
            ("ownerClientId", non_empty_string().optional()),
            ("ownerDeviceLabel", non_empty_string().optional()),
            ("batchSeq", number().int().positive()),
            ("fromSeq", number().int().positive()),
            ("toSeq", number().int().positive()),
            ("ops", array(task_stream_mirror_op_schema())),
            ("terminal", boolean()),
        ])
        .strict()
}

/// `taskRunLeaseTargetSchema`.
pub fn task_run_lease_target_schema() -> Schema {
    task_stream_mirror_target_schema()
}

/// `taskRunLeaseAcquireRequestSchema`.
pub fn task_run_lease_acquire_request_schema() -> Schema {
    task_stream_mirror_target_raw_schema()
        .extend([("leaseRequestId", non_empty_string())])
        .strict()
        .super_refine(|request, context| {
            add_workspace_key_issue(context, request);
            add_run_id_trace_id_issue(context, request);
        })
}

/// `taskRunLeaseResultSchema`.
pub fn task_run_lease_result_schema() -> Schema {
    discriminated_union(
        "acquired",
        vec![
            object([
                ("leaseRequestId", non_empty_string()),
                ("acquired", literal(true)),
                ("ownerHostId", non_empty_string()),
            ])
            .strict(),
            object([
                ("leaseRequestId", non_empty_string()),
                ("acquired", literal(false)),
                ("ownerHostId", non_empty_string()),
                ("reason", literal("owned_by_other_host")),
            ])
            .strict(),
        ],
    )
}

fn task_owner_command_base_schema() -> Schema {
    object([
        ("commandRequestId", non_empty_string()),
        ("workspacePath", non_empty_string()),
        ("workspaceIdentity", non_empty_string().optional()),
        ("workspaceKey", non_empty_string()),
        ("taskId", non_empty_string()),
        ("runId", non_empty_string()),
    ])
    .strict()
}

fn task_stop_generation_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([("type", literal("stop_generation"))])
        .strict()
}

fn task_respond_permission_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([
            ("type", literal("respond_permission")),
            ("permissionRequestId", non_empty_string()),
            ("optionId", non_empty_string()),
            ("response", zcode_permission_response_schema()),
        ])
        .strict()
}

fn task_respond_elicitation_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([
            ("type", literal("respond_elicitation")),
            ("elicitationRequestId", non_empty_string()),
            ("action", enum_(&["accept", "decline", "cancel"])),
            ("content", record(string(), unknown()).optional()),
        ])
        .strict()
}

fn task_respond_workspace_hook_review_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([
            ("type", literal("respond_workspace_hook_review")),
            ("remoteSessionId", non_empty_string().optional()),
            ("sessionId", non_empty_string()),
            (
                "bundleDigest",
                string().regex(
                    JsRegex::new("^[a-f0-9]{64}$", "u")
                        .expect("the digest pattern is a valid JavaScript expression"),
                ),
            ),
            ("reviewFlowId", non_empty_string()),
            ("generation", number().int().positive()),
            ("interactionId", non_empty_string()),
            ("decision", workspace_hook_review_decision_schema()),
        ])
        .strict()
        .super_refine(|command, context| {
            let has_remote_session = command
                .get("remoteSessionId")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty());
            let has_identity = command
                .get("workspaceIdentity")
                .and_then(Value::as_str)
                .is_some_and(|identity| !identity.is_empty());
            if has_remote_session && !has_identity {
                context.add_issue(custom_issue(
                    "workspaceIdentity",
                    "remote workspace Hook review response requires workspaceIdentity",
                ));
            }
        })
}

fn zcode_task_runtime_command_base_schema() -> Schema {
    object([
        ("commandId", non_empty_string()),
        ("taskId", non_empty_string()),
        ("traceId", non_empty_string()),
        ("workspacePath", non_empty_string()),
        ("workspaceIdentity", non_empty_string().optional()),
        ("workspaceKey", non_empty_string()),
        ("status", enum_(&["accepted", "running", "failed"])),
        ("createdAt", number().int().nonnegative()),
        ("updatedAt", number().int().nonnegative()),
        ("clientId", non_empty_string().optional()),
        ("clientLabel", non_empty_string().optional()),
        ("error", string().optional()),
    ])
    .strict()
}

fn zcode_task_runtime_command_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            zcode_task_runtime_command_base_schema()
                .extend([
                    ("type", literal("send_prompt")),
                    ("content", string()),
                    (
                        "attachments",
                        array(zcode_prompt_attachment_schema()).optional(),
                    ),
                    ("automationId", non_empty_string().optional()),
                ])
                .strict(),
        ],
    )
}

fn task_enqueue_command_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([
            ("type", literal("enqueue_task_command")),
            ("taskCommand", zcode_task_runtime_command_schema()),
        ])
        .strict()
}

fn task_promote_command_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([
            ("type", literal("promote_task_command")),
            ("commandId", non_empty_string()),
            ("clientMode", literal("web-remote-replayable")),
        ])
        .strict()
}

fn task_cancel_command_owner_command_request_schema() -> Schema {
    task_owner_command_base_schema()
        .extend([
            ("type", literal("cancel_task_command")),
            ("commandId", non_empty_string()),
            ("clientMode", literal("web-remote-replayable")),
        ])
        .strict()
}

fn owner_command_request_members() -> Vec<Schema> {
    vec![
        task_stop_generation_owner_command_request_schema(),
        task_respond_permission_owner_command_request_schema(),
        task_respond_elicitation_owner_command_request_schema(),
        task_respond_workspace_hook_review_owner_command_request_schema(),
        task_enqueue_command_owner_command_request_schema(),
        task_promote_command_owner_command_request_schema(),
        task_cancel_command_owner_command_request_schema(),
    ]
}

/// `taskOwnerCommandRequestSchema`.
pub fn task_owner_command_request_schema() -> Schema {
    discriminated_union("type", owner_command_request_members()).super_refine(|command, context| {
        add_workspace_key_issue(context, command);
    })
}

/// `taskOwnerCommandDeliverySchema`.
pub fn task_owner_command_delivery_schema() -> Schema {
    discriminated_union(
        "type",
        owner_command_request_members()
            .into_iter()
            .map(|member| {
                member
                    .extend([("requesterHostId", non_empty_string())])
                    .strict()
            })
            .collect(),
    )
    .super_refine(|command, context| {
        add_workspace_key_issue(context, command);
    })
}

/// `taskOwnerCommandErrorCodeSchema`.
pub fn task_owner_command_error_code_schema() -> Schema {
    enum_(&[
        "NO_ACTIVE_TASK_OWNER",
        "STALE_TASK_OWNER_COMMAND",
        "OWNER_COMMAND_FAILED",
    ])
}

/// `taskOwnerCommandResultSchema`.
pub fn task_owner_command_result_schema() -> Schema {
    discriminated_union(
        "success",
        vec![
            object([
                ("commandRequestId", non_empty_string()),
                ("success", literal(true)),
                (
                    "taskCommand",
                    zcode_task_runtime_command_schema().optional(),
                ),
            ])
            .strict(),
            object([
                ("commandRequestId", non_empty_string()),
                ("success", literal(false)),
                ("error", string()),
                ("code", task_owner_command_error_code_schema().optional()),
            ])
            .strict(),
        ],
    )
}

fn add_event_issues(event: &Value, context: &mut RefineCtx) {
    add_workspace_key_issue(context, event);
    if event.get("type").and_then(Value::as_str) == Some("task_stream_mirror_batch") {
        add_run_id_trace_id_issue(context, event);
    }
}

/// `taskRealtimeEventSchema`.
pub fn task_realtime_event_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            task_snapshot_invalidated_event_schema(),
            workspace_task_list_invalidated_event_schema(),
            task_stream_mirror_batch_event_raw_schema(),
        ],
    )
    .super_refine(add_event_issues)
}

/// `taskRealtimeDeliveredEventSchema`.
pub fn task_realtime_delivered_event_schema() -> Schema {
    let delivered = |member: Schema| {
        member
            .extend([
                ("originHostId", non_empty_string()),
                (
                    "deliveryPurpose",
                    task_realtime_delivery_purpose_schema().optional(),
                ),
            ])
            .strict()
    };
    discriminated_union(
        "type",
        vec![
            delivered(task_snapshot_invalidated_event_schema()),
            delivered(workspace_task_list_invalidated_event_schema()),
            delivered(task_stream_mirror_batch_event_raw_schema()),
        ],
    )
    .super_refine(add_event_issues)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn issues(schema: &Schema, value: &Value) -> (bool, Value) {
        let result = schema.safe_parse(value);
        if result.success {
            (true, result.data.unwrap_or(Value::Null))
        } else {
            let error = result.error.expect("a failure carries an error");
            (
                false,
                Value::Array(error.issues.iter().map(|issue| issue.to_json()).collect()),
            )
        }
    }

    // Pinned by `./x js lanes/q2/realtime_probe.ts`.
    #[test]
    fn matches_the_original() {
        let base = json!({"commandRequestId": "c", "workspacePath": "/w", "workspaceKey": "/w",
            "taskId": "t", "runId": "r"});
        let mut review = base.clone();
        review.as_object_mut().expect("object").extend(
            json!({"type": "respond_workspace_hook_review", "remoteSessionId": "rs",
                "sessionId": "s", "bundleDigest": "a".repeat(64), "reviewFlowId": "f",
                "generation": 1, "interactionId": "i",
                "decision": {"action": "trust_selected", "reviewItemIds": ["a"]}})
            .as_object()
            .expect("object")
            .clone(),
        );
        let identity_issue = json!([{"code": "custom", "path": ["workspaceIdentity"],
            "message": "remote workspace Hook review response requires workspaceIdentity"}]);
        assert_eq!(
            issues(&task_owner_command_request_schema(), &review),
            (false, identity_issue.clone())
        );
        let mut delivery = review.clone();
        delivery["requesterHostId"] = json!("h");
        assert_eq!(
            issues(&task_owner_command_delivery_schema(), &delivery),
            (false, identity_issue)
        );
        let mut stop = base.clone();
        stop["workspaceKey"] = json!("x");
        stop["type"] = json!("stop_generation");
        assert_eq!(
            issues(&task_owner_command_request_schema(), &stop),
            (
                false,
                json!([{"code": "custom", "path": ["workspaceKey"],
                    "message": "workspaceKey must match workspaceIdentity fallback rule"}])
            )
        );
        assert_eq!(
            issues(
                &task_stream_mirror_target_schema(),
                &json!({"workspacePath": "/w", "workspaceKey": "/w", "taskId": "t",
                    "runId": "r", "traceId": "x"})
            ),
            (
                false,
                json!([{"code": "custom", "path": ["runId"], "message": "runId must match traceId"}])
            )
        );
        let lease = json!({"leaseRequestId": "l", "acquired": false, "ownerHostId": "h",
            "reason": "owned_by_other_host"});
        assert_eq!(
            issues(&task_run_lease_result_schema(), &lease),
            (true, lease)
        );
        assert!(
            !task_run_lease_result_schema()
                .safe_parse(&json!({"leaseRequestId": "l", "acquired": "yes", "ownerHostId": "h"}))
                .success
        );
        assert_eq!(
            issues(
                &task_stream_mirror_publish_op_schema(),
                &json!({"kind": "user_message", "messageId": " m ", "content": "",
                    "timestamp": 1.5, "attachments": [{"kind": "file", "filename": "f",
                    "mimeType": "t", "sizeBytes": 1}]})
            ),
            (
                true,
                json!({"kind": "user_message", "messageId": "m", "content": "",
                    "attachments": [{"kind": "file", "filename": "f", "mimeType": "t",
                    "sizeBytes": 1}], "timestamp": 1.5})
            )
        );
        let passthrough = json!({"kind": "stream_event", "event": {"type": "x", "taskId": "t",
            "traceId": "tr", "extra": 1}});
        assert_eq!(
            issues(&task_stream_mirror_publish_op_schema(), &passthrough),
            (true, passthrough)
        );
        let invalidated = json!({"type": "task_snapshot_invalidated", "eventId": "e",
            "workspacePath": "/w", "workspaceIdentity": " id ", "workspaceKey": "id",
            "traceId": "t", "createdAt": 1, "reason": "task_pinned", "taskId": "t"});
        let parsed = issues(&task_realtime_event_schema(), &invalidated);
        assert_eq!(
            zc_json::stringify::to_string(&parsed.1),
            concat!(
                r#"{"eventId":"e","workspacePath":"/w","workspaceIdentity":"id","#,
                r#""workspaceKey":"id","traceId":"t","createdAt":1,"reason":"task_pinned","#,
                r#""type":"task_snapshot_invalidated","taskId":"t"}"#
            )
        );
        assert_eq!(resolve_workspace_key("/w", Some("  ")), "/w");
    }
}
