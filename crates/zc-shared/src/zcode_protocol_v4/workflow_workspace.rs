//! Port of `packages/shared/src/zcode-protocol-v4/workflow-workspace.ts`: the protocol
//! vocabulary of the workspace transcript.
//!
//! The `files.*` / `git.*` / `world.run` calls of a run are replayed in the side pane as tool
//! cards. The authority is the `dwf_node` row of the journal (`kind` in `{world-read,
//! world-run}`): `input_json` (migration 0030) gives the op and the arguments, `result_json`
//! gives the body.
//!
//! Two v4 queries, split like (1)/(3) of the user-facing artifacts:
//!   Workspace   the list of light rows (op / args / status / summary / times), **without
//!               bodies**; queried again when `lastEventSequence` of the live projection rises
//!   NodeResult  the body of one node, bounded shape-preservingly by maxBytes; fetched only on
//!               expand, cached per tab
//!
//! Layering: bodies never enter the list; the "how big / exit code / how many" of the list are
//! computed inside the database by the storage layer with SQLite's JSON functions. The same
//! family as workflowRunEvents: read-only, stateless, safe to resend on timeout, deliberately
//! not a v4 command, without atSeq / atLogEpoch (it reads the journal, there is no staleness to
//! guard against). A new method is naturally skew-safe.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string, unknown};

/// The display bounds of the workspace transcript. The numbers are the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowWorkspaceLimits {
    /// At most this many rows per list; beyond it the gateway cuts the tail and sets
    /// `truncated`.
    pub max_nodes: usize,
    /// The length of an `op` name (`git-changed-files` is the longest).
    pub max_op_length: usize,
    /// The number of arguments (at most 8 after the engine truncates; untruncated originals are
    /// at most 3 by the facade signatures).
    pub max_args: usize,
    /// The display length of a failure message; the host cuts longer ones.
    pub max_error_message_length: usize,
    /// At most this many bytes of a body are read back at once (truncated, not rejected: this
    /// is an audit surface, not the data surface of the script).
    pub result_max_bytes: usize,
}

/// `WORKFLOW_WORKSPACE_LIMITS`.
pub const WORKFLOW_WORKSPACE_LIMITS: WorkflowWorkspaceLimits = WorkflowWorkspaceLimits {
    max_nodes: 2000,
    max_op_length: 32,
    max_args: 16,
    max_error_message_length: 2000,
    result_max_bytes: 32 * 1024,
};

/// `workflowRunWorkspaceNodeKindSchema`.
pub fn workflow_run_workspace_node_kind_schema() -> Schema {
    enum_(WorkflowRunWorkspaceNodeKind::VALUES)
}

crate::wire_string_enum! {
    /// The type inferred from [`workflow_run_workspace_node_kind_schema`].
    pub enum WorkflowRunWorkspaceNodeKind {
        /// `"world-read"`
        WorldRead = "world-read",
        /// `"world-run"`
        WorldRun = "world-run",
    }
}

/// The status of a journal row (the wire mirror of `NodeRecordStatus`).
pub fn workflow_run_workspace_node_status_schema() -> Schema {
    enum_(WorkflowRunWorkspaceNodeStatus::VALUES)
}

crate::wire_string_enum! {
    /// The type inferred from [`workflow_run_workspace_node_status_schema`].
    pub enum WorkflowRunWorkspaceNodeStatus {
        /// `"running"`
        Running = "running",
        /// `"completed"`
        Completed = "completed",
        /// `"failed"`
        Failed = "failed",
    }
}

/// A structured failure: code + message of the journal `error_json` (the other fields stay off
/// the protocol).
pub fn workflow_run_workspace_node_error_schema() -> Schema {
    object([
        ("code", string().min(1).max(64)),
        (
            "message",
            string().max(WORKFLOW_WORKSPACE_LIMITS.max_error_message_length),
        ),
    ])
    .strict()
}

/// The type inferred from [`workflow_run_workspace_node_error_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowRunWorkspaceNodeError {
    /// The error code.
    pub code: String,
    /// The error message.
    pub message: String,
}

/// The summary of a list row: the numbers that can be reported without decoding the body.
/// Which are present depends on the op: array bodies (glob / grep / changedFiles) have
/// `resultCount`, `world.run` has `exitCode` and the byte counts of both outputs, string bodies
/// only `resultBytes`.
pub fn workflow_run_workspace_node_summary_schema() -> Schema {
    object([
        ("resultBytes", number().int().nonnegative()),
        ("resultCount", number().int().nonnegative().optional()),
        ("exitCode", number().int().optional()),
        ("stdoutBytes", number().int().nonnegative().optional()),
        ("stderrBytes", number().int().nonnegative().optional()),
    ])
    .strict()
}

/// The type inferred from [`workflow_run_workspace_node_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowRunWorkspaceNodeSummary {
    /// The serialized size of the body.
    pub result_bytes: u64,
    /// The element count of an array body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_count: Option<u64>,
    /// The exit code of `world.run`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    /// The stdout size of `world.run`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<u64>,
    /// The stderr size of `world.run`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<u64>,
}

/// One row of the workspace transcript. `op` / `args` come from `input_json`; historical rows
/// from before the upgrade lack both (the UI falls back to the step label of the static graph);
/// `inputTruncated` says that args are per-item string previews rather than the originals.
pub fn workflow_run_workspace_node_schema() -> Schema {
    object([
        ("siteId", string().min(1).max(64)),
        ("ordinal", number().int().nonnegative()),
        ("kind", workflow_run_workspace_node_kind_schema()),
        (
            "op",
            string()
                .min(1)
                .max(WORKFLOW_WORKSPACE_LIMITS.max_op_length)
                .optional(),
        ),
        (
            "args",
            array(unknown())
                .max(WORKFLOW_WORKSPACE_LIMITS.max_args)
                .optional(),
        ),
        ("inputTruncated", literal(true).optional()),
        ("status", workflow_run_workspace_node_status_schema()),
        (
            "error",
            workflow_run_workspace_node_error_schema().optional(),
        ),
        (
            "summary",
            workflow_run_workspace_node_summary_schema().optional(),
        ),
        ("createdAt", number().int().nonnegative()),
        ("updatedAt", number().int().nonnegative()),
    ])
    .strict()
}

/// The type inferred from [`workflow_run_workspace_node_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowRunWorkspaceNode {
    /// The call site id.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: u64,
    /// The node kind.
    pub kind: WorkflowRunWorkspaceNodeKind,
    /// The op name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<Value>>,
    /// `true` when the arguments are string previews.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_truncated: Option<bool>,
    /// The row status.
    pub status: WorkflowRunWorkspaceNodeStatus,
    /// The failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<WorkflowRunWorkspaceNodeError>,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<WorkflowRunWorkspaceNodeSummary>,
    /// When the journal row was created (epoch ms); the difference to `updated_at` is the
    /// duration of this step.
    pub created_at: i64,
    /// When the journal row was last updated (epoch ms).
    pub updated_at: i64,
}

// v4 query (1): workflowRunWorkspace (the list of light rows).

/// `v4ConversationWorkflowRunWorkspaceParamsSchema`.
pub fn v4_conversation_workflow_run_workspace_params_schema() -> Schema {
    object([("sessionId", string().min(1)), ("runId", string().min(1))]).strict()
}

/// The type inferred from [`v4_conversation_workflow_run_workspace_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct V4ConversationWorkflowRunWorkspaceParams {
    /// The session id.
    pub session_id: String,
    /// The run id.
    pub run_id: String,
}

/// `v4ConversationWorkflowRunWorkspaceResultSchema`.
pub fn v4_conversation_workflow_run_workspace_result_schema() -> Schema {
    object([
        (
            "nodes",
            array(workflow_run_workspace_node_schema()).max(WORKFLOW_WORKSPACE_LIMITS.max_nodes),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The type inferred from [`v4_conversation_workflow_run_workspace_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct V4ConversationWorkflowRunWorkspaceResult {
    /// In storage order (journal row id ascending = engine admission order).
    pub nodes: Vec<WorkflowRunWorkspaceNode>,
    /// The list exceeded maxNodes and was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

// v4 query (2): workflowRunNodeResult (the body of one node).
// Authorization lives on the CLI side (the port implementation): sessionId must be the
// parentSessionId of the run, otherwise the answer is the same as "no such node". The body is
// bounded **shape-preservingly** by maxBytes: strings cut at the tail, arrays drop their tail,
// the stdout / stderr of a run are cut separately; a card wants "what ran, and what the first
// few hundred lines were", not the all-or-nothing of a script.

/// `v4ConversationWorkflowRunNodeResultParamsSchema`.
pub fn v4_conversation_workflow_run_node_result_params_schema() -> Schema {
    object([
        ("sessionId", string().min(1)),
        ("runId", string().min(1)),
        ("siteId", string().min(1).max(64)),
        ("ordinal", number().int().nonnegative()),
        (
            "maxBytes",
            number()
                .int()
                .positive()
                .max(WORKFLOW_WORKSPACE_LIMITS.result_max_bytes)
                .optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`v4_conversation_workflow_run_node_result_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct V4ConversationWorkflowRunNodeResultParams {
    /// The session id.
    pub session_id: String,
    /// The run id.
    pub run_id: String,
    /// The call site id.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: u64,
    /// The default and the upper bound are both resultMaxBytes; the gateway clamps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

/// `v4ConversationWorkflowRunNodeResultResultSchema`.
pub fn v4_conversation_workflow_run_node_result_result_schema() -> Schema {
    object([
        ("status", workflow_run_workspace_node_status_schema()),
        ("result", unknown().optional()),
        (
            "error",
            workflow_run_workspace_node_error_schema().optional(),
        ),
        ("truncated", boolean()),
        ("totalBytes", number().int().nonnegative()),
    ])
    .strict()
}

/// The type inferred from [`v4_conversation_workflow_run_node_result_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct V4ConversationWorkflowRunNodeResultResult {
    /// The row status.
    pub status: WorkflowRunWorkspaceNodeStatus,
    /// The bounded body; absent on running and failed rows.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub result: Maybe<Value>,
    /// The failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<WorkflowRunWorkspaceNodeError>,
    /// Whether the body was truncated.
    pub truncated: bool,
    /// The serialized byte count before truncation.
    pub total_bytes: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn node_round_trips_and_rejects_extra_keys() {
        let node = json!({
            "siteId": "s1",
            "ordinal": 0,
            "kind": "world-run",
            "op": "run",
            "args": ["ls", {"cwd": "."}],
            "status": "completed",
            "summary": {"resultBytes": 10, "exitCode": 0, "stdoutBytes": 4, "stderrBytes": 0},
            "createdAt": 1,
            "updatedAt": 2
        });
        let parsed = workflow_run_workspace_node_schema()
            .parse(&node)
            .expect("valid node");
        let typed: WorkflowRunWorkspaceNode =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(
            serde_json::to_string(&typed).expect("serializes"),
            serde_json::to_string(&parsed).expect("serializes")
        );
        let mut extra = node.clone();
        extra["extra"] = json!(1);
        assert!(
            !workflow_run_workspace_node_schema()
                .safe_parse(&extra)
                .success
        );
        let mut bad_op = node;
        bad_op["op"] = json!("x".repeat(33));
        assert!(
            !workflow_run_workspace_node_schema()
                .safe_parse(&bad_op)
                .success
        );
    }

    #[test]
    fn node_result_bounds() {
        let params = json!({"sessionId": "s", "runId": "r", "siteId": "x", "ordinal": 1,
            "maxBytes": 32 * 1024});
        assert!(
            v4_conversation_workflow_run_node_result_params_schema()
                .safe_parse(&params)
                .success
        );
        let mut over = params;
        over["maxBytes"] = json!(32 * 1024 + 1);
        assert!(
            !v4_conversation_workflow_run_node_result_params_schema()
                .safe_parse(&over)
                .success
        );
        let result = json!({"status": "completed", "result": null, "truncated": false,
            "totalBytes": 4});
        let parsed = v4_conversation_workflow_run_node_result_result_schema()
            .parse(&result)
            .expect("valid result");
        let typed: V4ConversationWorkflowRunNodeResultResult =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert!(typed.result.is_null());
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }
}
