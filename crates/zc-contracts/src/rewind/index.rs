//! Port of `apps/zcode-cli/packages/contracts/src/rewind/index.ts`: rewind contracts, the
//! checkpoint payloads and the compact-aware helpers.
//!
//! Differences from the TypeScript:
//! - The `as const` objects of strings are enums with `as_str()`.
//! - The `parse*` functions and [`evaluate_rewind_target`] return [`ContractsError`] where the
//!   TypeScript throws a `ZodError` (`evaluateRewindTarget` parses the boundary item's
//!   `compactBoundary`, which throws when a custom `isBoundary` picked an item without a valid
//!   one).
//! - The generic helpers reach into their items the way the TypeScript does through their type
//!   bounds: [`select_active_conversation_branch`] takes the accessor of `message.info.id`, and
//!   [`evaluate_rewind_target`] reads `id` and `compactBoundary` from the item's JSON form unless
//!   `get_id` / `is_boundary` are given.
//! - `createdAt` / `triggeredAt: Date` are epoch milliseconds, ISO strings in JSON (lane o4's
//!   convention); the hunk numbers of a structured patch (`z.number()`) are `f64` written the
//!   way JavaScript writes numbers.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

use crate::compact::index::{
    CompactBoundaryPayload, compact_boundary_payload_schema, is_compact_boundary_item,
    parse_compact_boundary_payload,
};
use crate::errors::index::{ContractsError, parse_as};
use crate::interfaces::shared::MessageId;

fn diff_hunk_schema() -> Schema {
    object([
        ("oldStart", number()),
        ("oldLines", number()),
        ("newStart", number()),
        ("newLines", number()),
        ("lines", array(string())),
    ])
    .strict()
}

/// The type inferred from `diffHunkSchema`: one hunk of a structured patch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindDiffHunk {
    #[serde(with = "crate::events::session_events::js_number")]
    pub old_start: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub old_lines: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub new_start: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub new_lines: f64,
    pub lines: Vec<String>,
}

/// What a rewind restores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RewindScope {
    /// `"conversation"`
    #[serde(rename = "conversation")]
    Conversation,
    /// `"workspace"`
    #[serde(rename = "workspace")]
    Workspace,
    /// `"both"`
    #[serde(rename = "both")]
    Both,
}

impl RewindScope {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            RewindScope::Conversation => "conversation",
            RewindScope::Workspace => "workspace",
            RewindScope::Both => "both",
        }
    }
}

/// How a rewind is carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RewindStrategy {
    /// `"active_chain"`
    #[serde(rename = "active_chain")]
    ActiveChain,
    /// `"file_only"`
    #[serde(rename = "file_only")]
    FileOnly,
    /// `"fork_required"`
    #[serde(rename = "fork_required")]
    ForkRequired,
    /// `"unavailable"`
    #[serde(rename = "unavailable")]
    Unavailable,
}

impl RewindStrategy {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            RewindStrategy::ActiveChain => "active_chain",
            RewindStrategy::FileOnly => "file_only",
            RewindStrategy::ForkRequired => "fork_required",
            RewindStrategy::Unavailable => "unavailable",
        }
    }
}

/// Where the rewind target is relative to the active chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RewindTargetStatus {
    /// `"active_chain"`
    #[serde(rename = "active_chain")]
    ActiveChain,
    /// `"covered_by_compact"`
    #[serde(rename = "covered_by_compact")]
    CoveredByCompact,
    /// `"missing"`
    #[serde(rename = "missing")]
    Missing,
}

impl RewindTargetStatus {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            RewindTargetStatus::ActiveChain => "active_chain",
            RewindTargetStatus::CoveredByCompact => "covered_by_compact",
            RewindTargetStatus::Missing => "missing",
        }
    }
}

fn id() -> Schema {
    string().min(1)
}

fn scope_schema() -> Schema {
    enum_(&["conversation", "workspace", "both"])
}

/// The payload of a checkpoint-created event.
pub fn checkpoint_created_payload_schema() -> Schema {
    object([
        ("checkpointId", id()),
        ("messageId", id()),
        ("targetMessageId", id().optional()),
        ("toolMessageId", id().optional()),
        ("scope", scope_schema()),
        ("snapshotRef", id()),
        ("diffRef", id().optional()),
        ("fileCount", number().int().nonnegative().optional()),
        ("compactBoundaryId", id().optional()),
        ("coveredByCompact", boolean().optional()),
    ])
    .strict()
}

/// The type inferred from [`checkpoint_created_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointCreatedPayload {
    pub checkpoint_id: String,
    pub message_id: MessageId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_message_id: Option<MessageId>,
    pub scope: RewindScope,
    pub snapshot_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered_by_compact: Option<bool>,
}

/// The payload of a rewind-triggered event.
pub fn rewind_triggered_payload_schema() -> Schema {
    object([
        ("rewindId", id()),
        ("scope", scope_schema()),
        (
            "strategy",
            enum_(&["active_chain", "file_only", "fork_required", "unavailable"]),
        ),
        ("targetMessageId", id().optional()),
        ("targetCheckpointId", id().optional()),
        ("compactBoundaryId", id().optional()),
        ("restoredSnapshotRef", id().optional()),
        ("branchCutAfterMessageId", id().optional()),
        ("branchGeneration", number().int().nonnegative().optional()),
        ("createdMessageId", id().optional()),
        ("reason", id().optional()),
    ])
    .strict()
}

/// The type inferred from [`rewind_triggered_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindTriggeredPayload {
    pub rewind_id: String,
    pub scope: RewindScope,
    pub strategy: RewindStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_snapshot_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_cut_after_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_generation: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The artifact that keeps the workspace files as they were before a tool changed them.
pub fn workspace_checkpoint_artifact_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("kind", literal("workspace_file_before_change")),
        ("createdAt", id()),
        ("toolCallId", id()),
        ("toolName", id()),
        (
            "files",
            array(
                object([
                    ("path", id()),
                    ("existedBefore", boolean()),
                    ("beforeContent", string().nullable()),
                    ("afterContent", string().optional()),
                    (
                        "afterContentLength",
                        number().int().nonnegative().optional(),
                    ),
                    ("structuredPatch", array(diff_hunk_schema())),
                ])
                .strict(),
            )
            .min(1),
        ),
    ])
    .strict()
}

/// The `version: 1` literal of [`WorkspaceCheckpointArtifact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorkspaceCheckpointArtifactVersion {
    /// `1`
    #[default]
    V1,
}

impl Serialize for WorkspaceCheckpointArtifactVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(1)
    }
}

impl<'de> Deserialize<'de> for WorkspaceCheckpointArtifactVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u8::deserialize(deserializer)? {
            1 => Ok(WorkspaceCheckpointArtifactVersion::V1),
            other => Err(serde::de::Error::custom(format!(
                "invalid workspace checkpoint artifact version {other}"
            ))),
        }
    }
}

/// The `kind: "workspace_file_before_change"` literal of [`WorkspaceCheckpointArtifact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WorkspaceCheckpointArtifactKind {
    /// `"workspace_file_before_change"`
    #[default]
    #[serde(rename = "workspace_file_before_change")]
    WorkspaceFileBeforeChange,
}

/// One file of a [`WorkspaceCheckpointArtifact`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceCheckpointFile {
    pub path: String,
    pub existed_before: bool,
    /// `null` when the file did not exist.
    pub before_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_content_length: Option<i64>,
    pub structured_patch: Vec<RewindDiffHunk>,
}

/// The type inferred from [`workspace_checkpoint_artifact_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceCheckpointArtifact {
    pub version: WorkspaceCheckpointArtifactVersion,
    pub kind: WorkspaceCheckpointArtifactKind,
    pub created_at: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub files: Vec<WorkspaceCheckpointFile>,
}

/// What a session projection records about a checkpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointProjectionInfo {
    pub checkpoint_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered_by_compact: Option<bool>,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<i64>,
    pub message_id: MessageId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_message_id: Option<MessageId>,
    pub scope: RewindScope,
    pub snapshot_ref: String,
}

/// What a session projection records about a rewind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindProjectionInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub rewind_id: String,
    pub scope: RewindScope,
    pub strategy: RewindStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<MessageId>,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub triggered_at: i64,
}

/// The verdict of [`evaluate_rewind_target`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindTargetEvaluation {
    pub allowed_scopes: Vec<RewindScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary: Option<CompactBoundaryPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary_id: Option<String>,
    pub reason: String,
    pub strategy: RewindStrategy,
    pub target_status: RewindTargetStatus,
}

/// The `input` of [`evaluate_rewind_target`].
pub struct EvaluateRewindTargetInput<'a, T> {
    pub checkpoint_available: Option<bool>,
    /// `getId`; the item's `id` field when absent.
    pub get_id: Option<&'a dyn Fn(&T) -> String>,
    /// `isBoundary`; [`is_compact_boundary_item`] on the item when absent.
    pub is_boundary: Option<&'a dyn Fn(&T) -> bool>,
    pub items: &'a [T],
    pub scope: RewindScope,
    pub target_message_id: &'a str,
}

/// The `options` of [`select_active_conversation_branch`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ActiveConversationBranchOptions {
    pub branch_cut_after_message_id: Option<MessageId>,
    pub rewind_created_message_id: Option<MessageId>,
    pub rewind_kept_message_ids: Option<Vec<MessageId>>,
    pub rewind_target_message_id: Option<MessageId>,
}

/// `selectActiveConversationBranch(messages, options)`: the conversation's active branch, the
/// trimming shared by runtime resume, cold projection and stable fork. `message_id` reads
/// `message.info.id`.
pub fn select_active_conversation_branch<T: Clone>(
    messages: &[T],
    message_id: &dyn Fn(&T) -> &str,
    options: &ActiveConversationBranchOptions,
) -> Vec<T> {
    let Some(target) = non_empty(&options.rewind_target_message_id) else {
        return messages.to_vec();
    };
    let position_of = |id: &str| {
        messages
            .iter()
            .position(|message| message_id(message) == id)
    };
    let target_index = position_of(target);
    let kept: Vec<T> = match &options.rewind_kept_message_ids {
        Some(kept_ids) => {
            let mut messages_by_id: HashMap<&str, &T> = HashMap::new();
            for message in messages {
                messages_by_id.insert(message_id(message), message);
            }
            kept_ids
                .iter()
                .filter_map(|id| {
                    messages_by_id
                        .get(id.as_str())
                        .map(|message| (*message).clone())
                })
                .collect()
        }
        None => match target_index {
            Some(index) => messages[..index].to_vec(),
            None => messages.to_vec(),
        },
    };
    let kept_then_from = |start: Option<usize>| -> Vec<T> {
        match start {
            Some(start) => {
                let mut out = kept.clone();
                out.extend_from_slice(&messages[start..]);
                out
            }
            None => kept.clone(),
        }
    };

    if let Some(cut) = non_empty(&options.branch_cut_after_message_id) {
        // Rewind no longer writes a model-visible reminder. The cut cursor points straight at
        // the tail of the transcript before the commit; any canonical message appended later
        // automatically belongs to the new branch, and the old branch stays in the append-only
        // store.
        return kept_then_from(position_of(cut).map(|index| index + 1));
    }

    if options.rewind_kept_message_ids.is_some() {
        let Some(created) = non_empty(&options.rewind_created_message_id) else {
            return kept;
        };
        return kept_then_from(position_of(created));
    }
    if target_index.is_none() {
        return messages.to_vec();
    }
    let Some(created) = non_empty(&options.rewind_created_message_id) else {
        return kept;
    };
    kept_then_from(position_of(created))
}

/// A truthy optional string (`if (!options.x)` treats `""` as absent).
fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

/// `parseCheckpointCreatedPayload(input)`.
pub fn parse_checkpoint_created_payload(
    input: &Value,
) -> Result<CheckpointCreatedPayload, ContractsError> {
    parse_as(&checkpoint_created_payload_schema(), input)
}

/// `parseRewindTriggeredPayload(input)`.
pub fn parse_rewind_triggered_payload(
    input: &Value,
) -> Result<RewindTriggeredPayload, ContractsError> {
    parse_as(&rewind_triggered_payload_schema(), input)
}

/// `parseWorkspaceCheckpointArtifact(input)`.
pub fn parse_workspace_checkpoint_artifact(
    input: &Value,
) -> Result<WorkspaceCheckpointArtifact, ContractsError> {
    parse_as(&workspace_checkpoint_artifact_schema(), input)
}

/// `evaluateRewindTarget(input)`: whether and how the conversation and the workspace can be
/// rewound to the target message, given the last compact boundary of the chain.
pub fn evaluate_rewind_target<T: Serialize>(
    input: &EvaluateRewindTargetInput<'_, T>,
) -> Result<RewindTargetEvaluation, ContractsError> {
    let item_json = |item: &T| serde_json::to_value(item).unwrap_or(Value::Null);
    let get_id = |item: &T| match input.get_id {
        Some(get_id) => Some(get_id(item)),
        None => item_json(item)
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string),
    };
    let target_index = input
        .items
        .iter()
        .position(|item| get_id(item).as_deref() == Some(input.target_message_id));
    let boundary_index = input
        .items
        .iter()
        .rposition(|item| match input.is_boundary {
            Some(is_boundary) => is_boundary(item),
            None => is_compact_boundary_item(&item_json(item)),
        });
    let compact_boundary = match boundary_index {
        Some(index) => match item_json(&input.items[index]).get("compactBoundary") {
            Some(boundary) => Some(parse_compact_boundary_payload(boundary)?),
            // `parse(undefined)`: the schema's own "Required" error.
            None => {
                zc_schema::zod3::parse_opt(&compact_boundary_payload_schema(), None)?;
                None
            }
        },
        None => None,
    };
    let verdict = |allowed_scopes: Vec<RewindScope>,
                   reason: &str,
                   strategy: RewindStrategy,
                   target_status: RewindTargetStatus| RewindTargetEvaluation {
        allowed_scopes,
        compact_boundary_id: compact_boundary
            .as_ref()
            .map(|boundary| boundary.boundary_id.clone()),
        compact_boundary: compact_boundary.clone(),
        reason: reason.to_string(),
        strategy,
        target_status,
    };

    let Some(target_index) = target_index else {
        return Ok(verdict(
            Vec::new(),
            "target_not_found",
            RewindStrategy::Unavailable,
            RewindTargetStatus::Missing,
        ));
    };

    let checkpoint_available = input.checkpoint_available == Some(true);
    let covered_by_compact = boundary_index.is_some_and(|boundary| target_index < boundary);

    if !covered_by_compact {
        let allowed_scopes = active_chain_allowed_scopes(checkpoint_available);
        if !is_requested_scope_allowed(input.scope, &allowed_scopes) {
            return Ok(verdict(
                allowed_scopes,
                "checkpoint_required_for_workspace_rewind",
                RewindStrategy::Unavailable,
                RewindTargetStatus::ActiveChain,
            ));
        }
        return Ok(verdict(
            allowed_scopes,
            "target_in_active_chain",
            RewindStrategy::ActiveChain,
            RewindTargetStatus::ActiveChain,
        ));
    }

    if input.scope == RewindScope::Workspace && checkpoint_available {
        return Ok(verdict(
            vec![RewindScope::Workspace],
            "target_covered_by_compact_file_only_available",
            RewindStrategy::FileOnly,
            RewindTargetStatus::CoveredByCompact,
        ));
    }

    if input.scope == RewindScope::Workspace {
        return Ok(verdict(
            Vec::new(),
            "target_covered_by_compact_without_checkpoint",
            RewindStrategy::Unavailable,
            RewindTargetStatus::CoveredByCompact,
        ));
    }

    let allowed_scopes = if checkpoint_available {
        vec![
            RewindScope::Conversation,
            RewindScope::Workspace,
            RewindScope::Both,
        ]
    } else {
        vec![RewindScope::Conversation]
    };
    if !is_requested_scope_allowed(input.scope, &allowed_scopes) {
        return Ok(verdict(
            allowed_scopes,
            "checkpoint_required_for_workspace_rewind",
            RewindStrategy::Unavailable,
            RewindTargetStatus::CoveredByCompact,
        ));
    }
    // Messages and parts are append-only; a compaction is only a derived boundary of the active
    // provider history. A conversation rewind can cut the branch first and rebuild the compact
    // scope, so it must not force a child session any more.
    Ok(verdict(
        allowed_scopes,
        "target_covered_by_compact_active_branch_rebuild",
        RewindStrategy::ActiveChain,
        RewindTargetStatus::CoveredByCompact,
    ))
}

fn active_chain_allowed_scopes(checkpoint_available: bool) -> Vec<RewindScope> {
    if checkpoint_available {
        vec![
            RewindScope::Conversation,
            RewindScope::Workspace,
            RewindScope::Both,
        ]
    } else {
        vec![RewindScope::Conversation]
    }
}

fn is_requested_scope_allowed(scope: RewindScope, allowed_scopes: &[RewindScope]) -> bool {
    allowed_scopes.contains(&scope)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::compact::index::CompactContextItem;

    fn boundary_payload() -> CompactBoundaryPayload {
        parse_compact_boundary_payload(&json!({
            "boundaryId": "compact_1",
            "trigger": "manual",
            "summarySource": "model",
            "preCompactTokenCount": 120000,
            "truePostCompactTokenCount": 20000,
            "summarizedMessageCount": 8,
            "summaryMessageIds": ["msg_summary"],
            "traceId": "trace_1"
        }))
        .expect("valid boundary")
    }

    fn item(id: &str) -> CompactContextItem {
        CompactContextItem {
            id: id.to_string(),
            compact_boundary: None,
            is_compact_summary: None,
        }
    }

    fn boundary() -> CompactContextItem {
        CompactContextItem {
            compact_boundary: Some(boundary_payload()),
            ..item("boundary")
        }
    }

    fn evaluate(
        items: &[CompactContextItem],
        scope: RewindScope,
        target: &str,
        checkpoint_available: Option<bool>,
    ) -> RewindTargetEvaluation {
        evaluate_rewind_target(&EvaluateRewindTargetInput {
            checkpoint_available,
            get_id: None,
            is_boundary: None,
            items,
            scope,
            target_message_id: target,
        })
        .expect("evaluates")
    }

    #[test]
    fn validates_checkpoint_and_rewind_payloads_at_runtime() {
        let checkpoint = parse_checkpoint_created_payload(&json!({
            "checkpointId": "checkpoint_1",
            "messageId": "msg_1",
            "targetMessageId": "msg_1",
            "toolMessageId": "msg_assistant_1",
            "scope": "workspace",
            "snapshotRef": "artifact://snapshot_1"
        }))
        .expect("valid");
        assert_eq!(checkpoint.checkpoint_id, "checkpoint_1");
        assert_eq!(checkpoint.target_message_id.as_deref(), Some("msg_1"));
        assert_eq!(
            checkpoint.tool_message_id.as_deref(),
            Some("msg_assistant_1")
        );
        assert_eq!(checkpoint.scope, RewindScope::Workspace);

        let rewind = parse_rewind_triggered_payload(&json!({
            "rewindId": "rewind_1",
            "scope": "workspace",
            "strategy": "file_only",
            "branchCutAfterMessageId": "msg_cut",
            "branchGeneration": 2,
            "targetMessageId": "msg_1",
            "targetCheckpointId": "checkpoint_1"
        }))
        .expect("valid");
        assert_eq!(rewind.rewind_id, "rewind_1");
        assert_eq!(rewind.branch_generation, Some(2));
        assert_eq!(rewind.strategy, RewindStrategy::FileOnly);

        assert!(
            parse_checkpoint_created_payload(&json!({
                "checkpointId": "checkpoint_1",
                "messageId": "msg_1",
                "scope": "everything",
                "snapshotRef": "artifact://snapshot_1"
            }))
            .is_err()
        );
        assert!(
            parse_rewind_triggered_payload(&json!({
                "rewindId": "rewind_1",
                "scope": "workspace",
                "strategy": "time_travel"
            }))
            .is_err()
        );
    }

    #[test]
    fn validates_workspace_checkpoint_artifact_payloads() {
        let artifact = json!({
            "version": 1,
            "kind": "workspace_file_before_change",
            "createdAt": "2026-05-04T00:00:00.000Z",
            "toolCallId": "tool_1",
            "toolName": "Write",
            "files": [{
                "path": "/work/demo.ts",
                "existedBefore": true,
                "beforeContent": "old",
                "structuredPatch": [{
                    "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                    "lines": ["-old", "+new"]
                }]
            }]
        });
        let parsed = parse_workspace_checkpoint_artifact(&artifact).expect("valid");
        assert_eq!(
            parsed.kind,
            WorkspaceCheckpointArtifactKind::WorkspaceFileBeforeChange
        );
        assert_eq!(parsed.files[0].before_content.as_deref(), Some("old"));
        assert!(parsed.files[0].existed_before);
        assert_eq!(serde_json::to_value(&parsed).expect("serializes"), artifact);

        let mut empty = artifact;
        empty["files"] = json!([]);
        assert!(parse_workspace_checkpoint_artifact(&empty).is_err());
    }

    #[test]
    fn allows_conversation_rewind_when_the_target_is_in_the_active_chain() {
        let items = [
            item("old"),
            boundary(),
            item("msg_summary"),
            item("msg_after"),
        ];
        let result = evaluate(&items, RewindScope::Conversation, "msg_after", None);
        assert_eq!(result.compact_boundary_id.as_deref(), Some("compact_1"));
        assert_eq!(result.reason, "target_in_active_chain");
        assert_eq!(result.strategy, RewindStrategy::ActiveChain);
        assert_eq!(result.target_status, RewindTargetStatus::ActiveChain);
        assert_eq!(result.allowed_scopes, [RewindScope::Conversation]);
    }

    #[test]
    fn requires_a_checkpoint_for_workspace_rewind_even_inside_the_active_chain() {
        let items = [boundary(), item("msg_after")];
        let result = evaluate(&items, RewindScope::Workspace, "msg_after", Some(false));
        assert_eq!(result.reason, "checkpoint_required_for_workspace_rewind");
        assert_eq!(result.strategy, RewindStrategy::Unavailable);
        assert_eq!(result.target_status, RewindTargetStatus::ActiveChain);
    }

    #[test]
    fn allows_file_only_rewind_for_compact_covered_targets_with_checkpoints() {
        let items = [item("msg_before"), boundary(), item("msg_summary")];
        let result = evaluate(&items, RewindScope::Workspace, "msg_before", Some(true));
        assert_eq!(result.compact_boundary_id.as_deref(), Some("compact_1"));
        assert_eq!(
            result.reason,
            "target_covered_by_compact_file_only_available"
        );
        assert_eq!(result.strategy, RewindStrategy::FileOnly);
        assert_eq!(result.target_status, RewindTargetStatus::CoveredByCompact);
        assert_eq!(result.allowed_scopes, [RewindScope::Workspace]);

        let without = evaluate(&items, RewindScope::Workspace, "msg_before", None);
        assert_eq!(
            without.reason,
            "target_covered_by_compact_without_checkpoint"
        );
        assert!(without.allowed_scopes.is_empty());
    }

    #[test]
    fn rebuilds_the_active_branch_for_compact_covered_conversation_rewind() {
        let items = [item("msg_before"), boundary(), item("msg_summary")];
        let result = evaluate(&items, RewindScope::Conversation, "msg_before", Some(true));
        assert_eq!(
            result.reason,
            "target_covered_by_compact_active_branch_rebuild"
        );
        assert_eq!(result.strategy, RewindStrategy::ActiveChain);
        assert_eq!(result.target_status, RewindTargetStatus::CoveredByCompact);
        assert_eq!(
            result.allowed_scopes,
            [
                RewindScope::Conversation,
                RewindScope::Workspace,
                RewindScope::Both
            ]
        );
        let both = evaluate(&items, RewindScope::Both, "msg_before", None);
        assert_eq!(both.reason, "checkpoint_required_for_workspace_rewind");
        assert_eq!(both.target_status, RewindTargetStatus::CoveredByCompact);
    }

    #[test]
    fn selects_only_the_latest_append_only_branch_across_consecutive_branch_cuts() {
        let messages = [
            "old-user",
            "old-assistant",
            "edited-user",
            "edited-assistant",
            "final-user",
        ];
        fn id_of<'a>(message: &'a &str) -> &'a str {
            message
        }
        let selected = select_active_conversation_branch(
            &messages,
            &id_of,
            &ActiveConversationBranchOptions {
                branch_cut_after_message_id: Some("edited-assistant".to_string()),
                rewind_kept_message_ids: Some(Vec::new()),
                rewind_target_message_id: Some("edited-user".to_string()),
                rewind_created_message_id: None,
            },
        );
        assert_eq!(selected, ["final-user"]);
    }

    #[test]
    fn selects_branches_without_a_cut() {
        let messages = ["a", "b", "c", "d"];
        fn id_of<'a>(message: &'a &str) -> &'a str {
            message
        }
        let select = |options: ActiveConversationBranchOptions| {
            select_active_conversation_branch(&messages, &id_of, &options)
        };
        assert_eq!(select(ActiveConversationBranchOptions::default()), messages);
        let target = |target: &str| ActiveConversationBranchOptions {
            rewind_target_message_id: Some(target.to_string()),
            ..ActiveConversationBranchOptions::default()
        };
        assert_eq!(select(target("c")), ["a", "b"]);
        assert_eq!(select(target("zz")), messages);
        assert_eq!(
            select(ActiveConversationBranchOptions {
                rewind_created_message_id: Some("d".to_string()),
                ..target("b")
            }),
            ["a", "d"]
        );
        assert_eq!(
            select(ActiveConversationBranchOptions {
                rewind_kept_message_ids: Some(vec!["c".into(), "a".into(), "x".into()]),
                rewind_created_message_id: Some("d".to_string()),
                ..target("b")
            }),
            ["c", "a", "d"]
        );
    }

    #[test]
    fn marks_missing_targets_unavailable() {
        let items = [boundary(), item("msg_summary")];
        let result = evaluate(&items, RewindScope::Conversation, "missing", None);
        assert_eq!(result.reason, "target_not_found");
        assert_eq!(result.strategy, RewindStrategy::Unavailable);
        assert_eq!(result.target_status, RewindTargetStatus::Missing);
    }

    #[test]
    fn a_custom_boundary_predicate_without_a_payload_is_an_error() {
        let items = [item("a"), item("b")];
        let always = |_: &CompactContextItem| true;
        let result = evaluate_rewind_target(&EvaluateRewindTargetInput {
            checkpoint_available: None,
            get_id: None,
            is_boundary: Some(&always),
            items: &items,
            scope: RewindScope::Conversation,
            target_message_id: "a",
        });
        assert!(matches!(result, Err(ContractsError::Schema(_))));
    }
}
