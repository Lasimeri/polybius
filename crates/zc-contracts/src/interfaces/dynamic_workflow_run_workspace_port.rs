//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-workspace.port.ts`:
//! the read-side types of the workspace transcript of a dynamic workflow run.
//!
//! docs/dynamic-workflow/transcript-and-notifications.md. Split out for the same reason as the
//! situation section (dynamic-workflow-run-roster.port.ts) and retune
//! (dynamic-workflow-run-retune.port.ts): dynamic-workflow-run.port.ts hit the oxlint max-lines
//! limit (400 lines), and these six types form a group of their own (the list row and the body
//! of one `files.*` / `git.*` / `world.run` call). The public surface does not change: the main
//! file re-exports them unchanged.
//!
//! The structured failure shape stays in the main file (two fields of this group refer to it),
//! so a type is imported back from there: type only, no run-time edge; each file describes only
//! its own group.
//!
//! Difference from the TypeScript: the main file (dynamic_workflow_run_port.rs, which declares
//! `DynamicWorkflowRunError { code, message, providerStop? }`) is not ported yet, so the two
//! `error` fields hold that JSON object as a value; they become `DynamicWorkflowRunError` once
//! it is ported, with the same JSON shape.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;

use crate::tools::contract::True;

/// `DynamicWorkflowRunError` of dynamic-workflow-run.port.ts, as JSON (`{ code, message,
/// providerStop? }`).
pub type DynamicWorkflowRunErrorValue = Value;

/// The kind of a workspace node: the two world values of journal `dwf_node.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunWorkspaceNodeKind {
    /// `"world-read"`
    #[serde(rename = "world-read")]
    WorldRead,
    /// `"world-run"`
    #[serde(rename = "world-run")]
    WorldRun,
}

/// The state of a node row, = the journal's `NodeRecordStatus` (restated here on purpose, for
/// the same reason as the lifecycle status).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunWorkspaceNodeStatus {
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// The **summary** of a list row: the numbers that can be reported without decoding the body.
/// The storage layer computes them in the query with SQLite's JSON functions (`resultBytes` /
/// `resultCount` / `exitCode` / `stdoutBytes` / `stderrBytes`), and the port passes them
/// through. Which fields are present depends on the op: array bodies (glob / grep /
/// changedFiles) have `resultCount`, `world.run` has the exitCode and the byte counts of both
/// outputs, string bodies only `resultBytes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunWorkspaceNodeSummary {
    /// The UTF-8 byte count of the serialized body.
    pub result_bytes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<i64>,
}

/// One row of the workspace transcript: one `files.*` / `git.*` / `world.run` call, **without
/// the body**.
///
/// `op` / `args` come from the `input_json` added by migration 0030 (written at admission,
/// at most 4 KB); historical rows from before the upgrade have neither, and the UI falls back
/// to the step label of the static graph. `input_truncated` means the args are per-item string
/// previews rather than the original values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunWorkspaceNode {
    pub site_id: String,
    pub ordinal: i64,
    pub kind: DynamicWorkflowRunWorkspaceNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_truncated: Option<True>,
    pub status: DynamicWorkflowRunWorkspaceNodeStatus,
    /// The structured failure of a failed row (code + message of journal `error_json`; the other
    /// fields do not leave the port).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DynamicWorkflowRunErrorValue>,
    /// Only rows that settled successfully have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<DynamicWorkflowRunWorkspaceNodeSummary>,
    /// When the journal row was created / last updated (epoch milliseconds); their difference
    /// is the duration of this step.
    pub created_at: i64,
    pub updated_at: i64,
}

/// The paging bag of `DynamicWorkflowRunPort::read_workspace_node_result`: the byte limit of the
/// body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunWorkspaceNodeResultQuery {
    /// Required; the port **bounds** the body by it (truncates rather than refuses: this is an
    /// audit surface, not the script's data surface).
    pub max_bytes: i64,
}

/// The body of one workspace node: the `result`, bounded by shape.
///
/// Truncation **keeps the shape**: strings lose their tail, arrays lose trailing items, the
/// stdout / stderr of `world.run` each lose their tail; `truncated` says it happened and
/// `total_bytes` is the byte count before truncation. A running row has no body; a failed row
/// only has `error`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunWorkspaceNodeResult {
    pub status: DynamicWorkflowRunWorkspaceNodeStatus,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub result: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DynamicWorkflowRunErrorValue>,
    pub truncated: bool,
    pub total_bytes: i64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nodes_and_results_cross_json() {
        let node = json!({
            "siteId": "s1",
            "ordinal": 0,
            "kind": "world-run",
            "op": "world.run",
            "args": ["ls"],
            "inputTruncated": true,
            "status": "completed",
            "summary": { "resultBytes": 10, "exitCode": 0, "stdoutBytes": 4, "stderrBytes": 0 },
            "createdAt": 1,
            "updatedAt": 2
        });
        let parsed: DynamicWorkflowRunWorkspaceNode =
            serde_json::from_value(node.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), node);
        let result =
            json!({ "status": "completed", "result": null, "truncated": false, "totalBytes": 4 });
        let parsed: DynamicWorkflowRunWorkspaceNodeResult =
            serde_json::from_value(result.clone()).expect("reads");
        assert_eq!(parsed.result, Maybe::Null);
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), result);
    }
}
