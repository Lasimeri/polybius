//! Port of `packages/shared/src/zcode-protocol-v4/sessions-index.ts`: the sessions-index topic,
//! the liveness data source of the session list; conflated latest state, never overflows.
//!
//! Differences from the TypeScript: the types inferred from the schemas are written out with
//! named enums; the two delta members and the two reconcile members are serde enums tagged by
//! `op` and by the boolean `exists` (the latter as an untagged pair of structs whose literal
//! fields keep them apart).

use serde::{Deserialize, Serialize};
use zc_schema::schema::{Schema, array, boolean, enum_, literal, number, object, string};

use crate::zcode_protocol_v4::core::timestamp_schema;
use crate::zcode_protocol_v4::sessions_index_workflow_activity::{
    SessionWorkflowActivity, session_workflow_activity_schema,
};
use crate::zcode_protocol_v4::snapshot::{
    GoalStatus, InteractionAutoResolution, SessionPhase, SessionTitleSource, goal_state_schema,
    interaction_auto_resolution_schema, session_meta_state_schema, session_phase_schema,
};

fn shape_field(schema: &Schema, key: &str) -> Schema {
    schema
        .shape()
        .and_then(|shape| shape.iter().find(|(name, _)| name == key))
        .map(|(_, field)| field.clone())
        .expect("the snapshot schemas are objects with this field")
}

/// The pending interaction summary of a session (`sessionPendingInteractionSummarySchema`).
pub fn session_pending_interaction_summary_schema() -> Schema {
    object([
        ("interactionId", string()),
        ("kind", enum_(&["permission", "userInput"])),
        // Only the light tool identity is sent, so the side bar can tell AskUserQuestion from
        // other blocking confirmations; no question or answer is carried.
        ("toolName", string().optional()),
        (
            "autoResolution",
            interaction_auto_resolution_schema().optional(),
        ),
    ])
}

/// The kind of a summarized pending interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionPendingInteractionKind {
    /// A permission request.
    Permission,
    /// A user input request.
    UserInput,
}

/// The type inferred from [`session_pending_interaction_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPendingInteractionSummary {
    /// The interaction.
    pub interaction_id: String,
    /// The kind.
    pub kind: SessionPendingInteractionKind,
    /// The tool name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The automatic resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_resolution: Option<InteractionAutoResolution>,
}

/// The pending interaction counts (`pendingInteractionSummarySchema`).
pub fn pending_interaction_summary_schema() -> Schema {
    object([
        ("permissionCount", number().int().nonnegative()),
        ("userInputCount", number().int().nonnegative()),
    ])
}

/// The type inferred from [`pending_interaction_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInteractionSummary {
    /// Pending permission requests.
    pub permission_count: u64,
    /// Pending user input requests.
    pub user_input_count: u64,
}

/// The last outcome of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionLastOutcome {
    /// Completed.
    Completed,
    /// Error.
    Error,
    /// Interrupted.
    Interrupted,
}

/// One session of the list (`sessionSummarySchema`).
pub fn session_summary_schema() -> Schema {
    object([
        ("sessionId", string()),
        ("workspaceId", string()),
        // The fork tree.
        ("parentSessionId", string().optional()),
        ("title", string()),
        // custom = renamed explicitly by the user; default / generated are not manual titles in
        // the product sense. Optional for old sessions-index frames / persisted summaries.
        (
            "titleSource",
            shape_field(&session_meta_state_schema(), "titleSource").optional(),
        ),
        (
            "lastOutcome",
            enum_(&["completed", "error", "interrupted"]).optional(),
        ),
        ("phase", session_phase_schema()),
        ("sessionEnded", boolean()),
        // For the list dot (a boolean is kept here so the side bar need not subscribe to all of
        // backgroundWorks).
        ("hasBackgroundWork", boolean()),
        // The side bar workflow run line: a bounded run summary with only the fields the mini
        // track needs; absent when the session has no run. Optional for old frames / CLIs.
        (
            "workflowActivity",
            session_workflow_activity_schema().optional(),
        ),
        (
            "pendingInteraction",
            session_pending_interaction_summary_schema().optional(),
        ),
        // The side bar only needs kind / count; no questions, commands, answers or other
        // sensitive payloads. Optional for old frames / stored summaries.
        (
            "pendingInteractionSummary",
            pending_interaction_summary_schema().optional(),
        ),
        (
            "goalStatus",
            shape_field(&goal_state_schema(), "status").optional(),
        ),
        // Unread derivation: the client keeps lastSeenActivityAt locally and compares (not seq,
        // the epoch resets).
        ("lastActivityAt", timestamp_schema()),
        // At most 120 characters.
        ("lastAssistantPreview", string().optional()),
        ("createdAt", timestamp_schema()),
    ])
}

/// The type inferred from [`session_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    /// The session.
    pub session_id: String,
    /// The workspace.
    pub workspace_id: String,
    /// The parent session (fork tree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The title.
    pub title: String,
    /// Where the title came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_source: Option<SessionTitleSource>,
    /// The last outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_outcome: Option<SessionLastOutcome>,
    /// The phase.
    pub phase: SessionPhase,
    /// The session ended.
    pub session_ended: bool,
    /// Background work exists.
    pub has_background_work: bool,
    /// The workflow activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_activity: Option<SessionWorkflowActivity>,
    /// The head pending interaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_interaction: Option<SessionPendingInteractionSummary>,
    /// The pending interaction counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_interaction_summary: Option<PendingInteractionSummary>,
    /// The goal status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_status: Option<GoalStatus>,
    /// The last activity.
    pub last_activity_at: i64,
    /// A preview of the last assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_preview: Option<String>,
    /// Created at.
    pub created_at: i64,
}

/// The sessions-index snapshot (`sessionsIndexSnapshotSchema`).
pub fn sessions_index_snapshot_schema() -> Schema {
    object([
        ("protocolVersion", literal(1)),
        ("workspaceId", string()),
        // The host-level list log generation (unrelated to each session's logEpoch).
        ("logEpoch", string()),
        // Unordered; sorting is client display logic.
        ("sessions", array(session_summary_schema())),
    ])
}

/// The type inferred from [`sessions_index_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsIndexSnapshot {
    /// Always 1.
    pub protocol_version: u64,
    /// The workspace.
    pub workspace_id: String,
    /// The list log generation.
    pub log_epoch: String,
    /// The sessions.
    pub sessions: Vec<SessionSummary>,
}

/// A sessions-index delta (`sessionsIndexDeltaSchema`).
pub fn sessions_index_delta_schema() -> Schema {
    zc_schema::discriminated_union(
        "op",
        vec![
            // Conflation key = sessionId.
            object([
                ("op", literal("session.upserted")),
                ("session", session_summary_schema()),
            ]),
            object([("op", literal("session.removed")), ("sessionId", string())]),
        ],
    )
}

/// The type inferred from [`sessions_index_delta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all_fields = "camelCase")]
pub enum SessionsIndexDelta {
    /// A session was inserted or replaced.
    #[serde(rename = "session.upserted")]
    SessionUpserted {
        /// The session.
        session: Box<SessionSummary>,
    },
    /// A session was removed.
    #[serde(rename = "session.removed")]
    SessionRemoved {
        /// The session.
        session_id: String,
    },
}

/// The parameters of a reconcile query (`sessionsIndexReconcileParamsSchema`). Absence from the
/// snapshot is not deletion; persistent facts are queried by explicit id, without creating or
/// restoring runtime instances.
pub fn sessions_index_reconcile_params_schema() -> Schema {
    object([
        ("workspaceId", string().min(1)),
        ("sessionIds", array(string().min(1)).max(256)),
    ])
    .strict()
}

/// The type inferred from [`sessions_index_reconcile_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsIndexReconcileParams {
    /// The workspace.
    pub workspace_id: String,
    /// The sessions (at most 256).
    pub session_ids: Vec<String>,
}

/// The result of a reconcile query (`sessionsIndexReconcileResultSchema`).
pub fn sessions_index_reconcile_result_schema() -> Schema {
    object([(
        "sessions",
        array(zc_schema::discriminated_union(
            "exists",
            vec![
                object([
                    ("sessionId", string()),
                    ("exists", literal(false)),
                    ("deleted", literal(false)),
                ])
                .strict(),
                object([
                    ("sessionId", string()),
                    ("exists", literal(true)),
                    ("deleted", boolean()),
                    ("title", string()),
                    (
                        "titleSource",
                        shape_field(&session_meta_state_schema(), "titleSource"),
                    ),
                    ("createdAt", timestamp_schema()),
                    ("updatedAt", timestamp_schema()),
                    (
                        "lastOutcome",
                        enum_(&["completed", "error", "interrupted"]).optional(),
                    ),
                ])
                .strict(),
            ],
        ))
        .max(256),
    )])
    .strict()
}

/// A reconciled session that does not exist (`exists: false`, `deleted: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsIndexMissingSession {
    /// The session.
    pub session_id: String,
    /// Always false.
    pub exists: bool,
    /// Always false.
    pub deleted: bool,
}

/// A reconciled session that exists (`exists: true`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsIndexExistingSession {
    /// The session.
    pub session_id: String,
    /// Always true.
    pub exists: bool,
    /// Whether it is deleted.
    pub deleted: bool,
    /// The title.
    pub title: String,
    /// Where the title came from.
    pub title_source: SessionTitleSource,
    /// Created at.
    pub created_at: i64,
    /// Updated at.
    pub updated_at: i64,
    /// The last outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_outcome: Option<SessionLastOutcome>,
}

/// One reconciled session; the existing shape is tried first (it requires `title`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SessionsIndexReconciledSession {
    /// The session exists.
    Existing(SessionsIndexExistingSession),
    /// The session does not exist.
    Missing(SessionsIndexMissingSession),
}

/// The type inferred from [`sessions_index_reconcile_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionsIndexReconcileResult {
    /// The sessions.
    pub sessions: Vec<SessionsIndexReconciledSession>,
}

/// Builds the sessions-index topic key (the dual of [`parse_sessions_index_topic`]).
pub fn sessions_index_topic(workspace_id: &str) -> String {
    format!("sessions-index/{workspace_id}")
}

/// Parses a sessions-index topic key (`"sessions-index/<workspaceId>"`).
pub fn parse_sessions_index_topic(topic: &str) -> Option<&str> {
    topic
        .strip_prefix("sessions-index/")
        .filter(|workspace_id| !workspace_id.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn topics_round_trip() {
        assert_eq!(sessions_index_topic("w1"), "sessions-index/w1");
        assert_eq!(parse_sessions_index_topic("sessions-index/w1"), Some("w1"));
        assert_eq!(parse_sessions_index_topic("sessions-index/"), None);
        assert_eq!(parse_sessions_index_topic("conversation/w1"), None);
    }

    fn summary() -> Value {
        json!({
            "sessionId": "s", "workspaceId": "w", "title": "t", "titleSource": "custom",
            "phase": "completedSuccess", "sessionEnded": true, "hasBackgroundWork": false,
            "pendingInteraction": {"interactionId": "i", "kind": "userInput", "toolName": "AskUserQuestion"},
            "pendingInteractionSummary": {"permissionCount": 0, "userInputCount": 1},
            "goalStatus": "notSatisfied", "lastActivityAt": 9, "createdAt": 1
        })
    }

    #[test]
    fn deltas_round_trip() {
        let delta = json!({"op": "session.upserted", "session": summary()});
        let parsed = sessions_index_delta_schema().parse(&delta).expect("valid");
        assert_eq!(parsed, delta);
        let typed: SessionsIndexDelta = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(delta));
        let removed = json!({"op": "session.removed", "sessionId": "s"});
        let typed: SessionsIndexDelta = serde_json::from_value(removed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(removed));
    }

    #[test]
    fn reconcile_results_are_strict() {
        let result = json!({"sessions": [
            {"sessionId": "a", "exists": false, "deleted": false},
            {"sessionId": "b", "exists": true, "deleted": true, "title": "t", "titleSource": "default",
             "createdAt": 1, "updatedAt": 2, "lastOutcome": "interrupted"}
        ]});
        let parsed = sessions_index_reconcile_result_schema()
            .parse(&result)
            .expect("valid");
        let typed: SessionsIndexReconcileResult =
            zc_schema::typed::from_value(parsed).expect("typed");
        assert!(matches!(
            typed.sessions[0],
            SessionsIndexReconciledSession::Missing(_)
        ));
        assert!(matches!(
            typed.sessions[1],
            SessionsIndexReconciledSession::Existing(_)
        ));
        assert_eq!(serde_json::to_value(&typed).ok(), Some(result));
        let deleted_missing =
            json!({"sessions": [{"sessionId": "a", "exists": false, "deleted": true}]});
        assert!(
            sessions_index_reconcile_result_schema()
                .parse(&deleted_missing)
                .is_err()
        );
        assert!(
            sessions_index_reconcile_params_schema()
                .parse(&json!({"workspaceId": "", "sessionIds": []}))
                .is_err()
        );
    }
}
