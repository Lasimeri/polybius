//! Port of `packages/shared/src/zcode-protocol-v4/workspace-hook-review.ts`: the trust review
//! of workspace hooks (commands, requests and the presentation request).
//!
//! The issues of the `superRefine` checks are built with the keys in the TypeScript order
//! (`code`, `path`, `message`).

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, enum_, literal, number,
    object, string,
};

use super::core::{Timestamp, timestamp_schema};

fn non_empty_string_schema() -> Schema {
    string().trim().min(1)
}

fn positive_integer_schema() -> Schema {
    number().int().positive()
}

fn nonnegative_integer_schema() -> Schema {
    number().int().nonnegative()
}

fn sha256_digest_schema() -> Schema {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    let regex = REGEX
        .get_or_init(|| JsRegex::new("^[a-f0-9]{64}$", "u").expect("the digest pattern is valid"))
        .clone();
    string().regex(regex)
}

/// The trust states of a reviewed hook.
pub fn workspace_hook_review_trust_state_schema() -> Schema {
    enum_(&[
        "not_applicable",
        "pending_trust",
        "trusted_persistent",
        "blocked_untrusted",
        "blocked_policy",
        "revoked",
        "stale_digest",
    ])
}

/// The type inferred from [`workspace_hook_review_trust_state_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceHookReviewTrustState {
    /// `"not_applicable"`
    NotApplicable,
    /// `"pending_trust"`
    PendingTrust,
    /// `"trusted_persistent"`
    TrustedPersistent,
    /// `"blocked_untrusted"`
    BlockedUntrusted,
    /// `"blocked_policy"`
    BlockedPolicy,
    /// `"revoked"`
    Revoked,
    /// `"stale_digest"`
    StaleDigest,
}

fn string_items(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn custom_issue_at(path: Vec<PathSegment>, message: &str) -> IssueSpec {
    IssueSpec::new(IssueCode::Custom)
        .path(path)
        .message(message)
}

fn key_path(keys: &[&str]) -> Vec<PathSegment> {
    keys.iter()
        .map(|key| PathSegment::Key((*key).to_owned()))
        .collect()
}

fn add_duplicate_item_issue(values: &[&str], context: &mut RefineCtx, path: Vec<PathSegment>) {
    let unique: HashSet<&&str> = values.iter().collect();
    if unique.len() == values.len() {
        return;
    }
    context.add_issue(custom_issue_at(path, "review item ids must be unique"));
}

/// The decision of a review.
pub fn workspace_hook_review_decision_schema() -> Schema {
    object([
        ("action", literal("trust_selected")),
        ("reviewItemIds", array(non_empty_string_schema()).min(1)),
    ])
    .strict()
    .super_refine(|decision, context| {
        if let Some(ids) = decision.get("reviewItemIds") {
            add_duplicate_item_issue(&string_items(ids), context, key_path(&["reviewItemIds"]));
        }
    })
}

/// The literal `action: "trust_selected"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewAction {
    /// `"trust_selected"`
    #[default]
    #[serde(rename = "trust_selected")]
    TrustSelected,
}

/// The type inferred from [`workspace_hook_review_decision_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewDecision {
    /// Always `"trust_selected"`.
    pub action: WorkspaceHookReviewAction,
    /// The trusted review items (unique, at least one).
    pub review_item_ids: Vec<String>,
}

/// The target of a review command.
pub fn workspace_hook_review_command_target_schema() -> Schema {
    object([
        ("sessionId", non_empty_string_schema()),
        ("taskId", non_empty_string_schema()),
        ("runId", non_empty_string_schema()),
        ("remoteSessionId", non_empty_string_schema().optional()),
        ("workspaceIdentity", non_empty_string_schema()),
        ("bundleDigest", sha256_digest_schema()),
        ("reviewFlowId", non_empty_string_schema()),
        ("generation", positive_integer_schema()),
        ("interactionId", non_empty_string_schema()),
    ])
    .strict()
}

/// The type inferred from [`workspace_hook_review_command_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewCommandTarget {
    /// The session.
    pub session_id: String,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
    /// The review flow.
    pub review_flow_id: String,
    /// The flow generation.
    pub generation: u64,
    /// The interaction.
    pub interaction_id: String,
}

/// The target of revoking trust.
pub fn workspace_hook_trust_revoke_target_schema() -> Schema {
    object([
        ("sessionId", non_empty_string_schema()),
        ("remoteSessionId", non_empty_string_schema().optional()),
        ("workspaceIdentity", non_empty_string_schema()),
        ("bundleDigest", sha256_digest_schema()),
        (
            "hookDeclarationDigests",
            array(sha256_digest_schema()).min(1),
        ),
    ])
    .strict()
    .super_refine(|target, context| {
        add_duplicate_item_issue(
            &string_items(&target["hookDeclarationDigests"]),
            context,
            key_path(&["hookDeclarationDigests"]),
        );
    })
}

/// The type inferred from [`workspace_hook_trust_revoke_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustRevokeTarget {
    /// The session.
    pub session_id: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
    /// The SHA-256 digests of the declarations to revoke (unique, at least one).
    pub hook_declaration_digests: Vec<String>,
}

// Soft gate: the command target that opens a review flow on demand. A clone of the non-flow
// target variant of revoke, without hookDeclarationDigests (the review flow pulls every pending
// item from the current snapshot instead of named declarations).
/// The target of requesting a review.
pub fn request_workspace_hook_review_target_schema() -> Schema {
    object([
        ("sessionId", non_empty_string_schema()),
        ("remoteSessionId", non_empty_string_schema().optional()),
        ("workspaceIdentity", non_empty_string_schema()),
        ("bundleDigest", sha256_digest_schema()),
    ])
    .strict()
}

/// The type inferred from [`request_workspace_hook_review_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestWorkspaceHookReviewTarget {
    /// The session.
    pub session_id: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
}

const PENDING_TRUST_STATES: [&str; 3] = ["pending_trust", "revoked", "stale_digest"];

/// The payload of a review request.
pub fn workspace_hook_review_request_payload_schema() -> Schema {
    object([
        ("kind", literal("workspaceHookReview")),
        ("reviewFlowId", non_empty_string_schema()),
        ("generation", positive_integer_schema()),
        ("interactionId", non_empty_string_schema()),
        ("sessionId", non_empty_string_schema()),
        ("taskId", non_empty_string_schema()),
        ("runId", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema()),
        ("workspaceLabel", non_empty_string_schema()),
        ("remoteSessionId", non_empty_string_schema().optional()),
        ("bundleDigest", sha256_digest_schema()),
        ("createdAt", timestamp_schema()),
        ("deadlineAt", timestamp_schema()),
        (
            "sourceFiles",
            array(
                object([
                    ("path", non_empty_string_schema()),
                    ("displayPath", non_empty_string_schema()),
                    ("editable", boolean()),
                ])
                .strict(),
            ),
        ),
        (
            "summary",
            object([
                ("eventCount", nonnegative_integer_schema()),
                ("hookCount", nonnegative_integer_schema()),
                ("pendingCount", nonnegative_integer_schema()),
            ])
            .strict(),
        ),
        (
            "items",
            array(
                object([
                    ("reviewItemId", non_empty_string_schema()),
                    (
                        "event",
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
                    ("matcher", string().optional()),
                    ("type", enum_(&["command", "process"])),
                    ("displayName", non_empty_string_schema()),
                    ("displayCommand", non_empty_string_schema()),
                    ("sourcePath", non_empty_string_schema()),
                    ("resolvedTimeoutMs", positive_integer_schema()),
                    ("resolvedMaxOutputBytes", positive_integer_schema()),
                    ("executionMode", enum_(&["foreground", "background"])),
                    ("configuredEnabled", boolean()),
                    ("editable", boolean()),
                    ("trustState", workspace_hook_review_trust_state_schema()),
                ])
                .strict(),
            ),
        ),
        ("warningCode", literal("workspace_hooks_execute_code")),
    ])
    .strict()
    .super_refine(|request, context| {
        let number_at = |value: &Value| value.as_f64().unwrap_or(f64::NAN);
        if number_at(&request["deadlineAt"]) < number_at(&request["createdAt"]) {
            context.add_issue(custom_issue_at(
                key_path(&["deadlineAt"]),
                "deadlineAt must not precede createdAt",
            ));
        }
        let items = request["items"].as_array().cloned().unwrap_or_default();
        let summary = &request["summary"];
        if number_at(&summary["hookCount"]) != items.len() as f64 {
            context.add_issue(custom_issue_at(
                key_path(&["summary", "hookCount"]),
                "hookCount must match the immutable request items",
            ));
        }
        let events: HashSet<&str> = items
            .iter()
            .filter_map(|item| item["event"].as_str())
            .collect();
        if number_at(&summary["eventCount"]) != events.len() as f64 {
            context.add_issue(custom_issue_at(
                key_path(&["summary", "eventCount"]),
                "eventCount must match the immutable request items",
            ));
        }
        let pending_count = items
            .iter()
            .filter(|item| {
                item["trustState"]
                    .as_str()
                    .is_some_and(|state| PENDING_TRUST_STATES.contains(&state))
            })
            .count();
        if number_at(&summary["pendingCount"]) != pending_count as f64 {
            context.add_issue(custom_issue_at(
                key_path(&["summary", "pendingCount"]),
                "pendingCount must match pending admission items",
            ));
        }
        let ids: Vec<&str> = items
            .iter()
            .filter_map(|item| item["reviewItemId"].as_str())
            .collect();
        add_duplicate_item_issue(&ids, context, key_path(&["items"]));
    })
}

/// The literal `kind: "workspaceHookReview"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewRequestKind {
    /// `"workspaceHookReview"`
    #[default]
    #[serde(rename = "workspaceHookReview")]
    WorkspaceHookReview,
}

/// The literal `warningCode: "workspace_hooks_execute_code"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewWarningCode {
    /// `"workspace_hooks_execute_code"`
    #[default]
    #[serde(rename = "workspace_hooks_execute_code")]
    WorkspaceHooksExecuteCode,
}

/// One configuration file of the review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewSourceFile {
    /// The path.
    pub path: String,
    /// The display path.
    pub display_path: String,
    /// Whether the UI may edit it.
    pub editable: bool,
}

/// The counts of the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewSummary {
    /// Distinct events of the items.
    pub event_count: u64,
    /// The number of items.
    pub hook_count: u64,
    /// Items pending admission.
    pub pending_count: u64,
}

/// The kind of a reviewed hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceHookReviewItemType {
    /// `"command"`
    Command,
    /// `"process"`
    Process,
}

/// How a reviewed hook runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceHookReviewExecutionMode {
    /// `"foreground"`
    Foreground,
    /// `"background"`
    Background,
}

/// One reviewed hook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewItem {
    /// The review item.
    pub review_item_id: String,
    /// The hook event.
    pub event: super::super::workspace_hook_config::WorkspaceHookEventName,
    /// The tool matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// Command or process.
    #[serde(rename = "type")]
    pub type_: WorkspaceHookReviewItemType,
    /// The display name.
    pub display_name: String,
    /// The command shown.
    pub display_command: String,
    /// The configuration file.
    pub source_path: String,
    /// The resolved timeout.
    pub resolved_timeout_ms: u64,
    /// The resolved output limit.
    pub resolved_max_output_bytes: u64,
    /// Foreground or background.
    pub execution_mode: WorkspaceHookReviewExecutionMode,
    /// Whether the hook is enabled by configuration.
    pub configured_enabled: bool,
    /// Whether the UI may edit it.
    pub editable: bool,
    /// The trust state.
    pub trust_state: WorkspaceHookReviewTrustState,
}

/// The type inferred from [`workspace_hook_review_request_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewRequestPayload {
    /// Always `"workspaceHookReview"`.
    pub kind: WorkspaceHookReviewRequestKind,
    /// The review flow.
    pub review_flow_id: String,
    /// The flow generation.
    pub generation: u64,
    /// The interaction.
    pub interaction_id: String,
    /// The session.
    pub session_id: String,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The workspace label.
    pub workspace_label: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
    /// When the request was created.
    pub created_at: Timestamp,
    /// When it expires.
    pub deadline_at: Timestamp,
    /// The configuration files.
    pub source_files: Vec<WorkspaceHookReviewSourceFile>,
    /// The counts.
    pub summary: WorkspaceHookReviewSummary,
    /// The items.
    pub items: Vec<WorkspaceHookReviewItem>,
    /// Always `"workspace_hooks_execute_code"`.
    pub warning_code: WorkspaceHookReviewWarningCode,
}

/// The request to present a review in settings.
pub fn present_workspace_hook_review_request_schema() -> Schema {
    object([
        ("reviewFlowId", non_empty_string_schema()),
        ("generation", positive_integer_schema()),
        ("interactionId", non_empty_string_schema()),
        ("sessionId", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema()),
        ("bundleDigest", sha256_digest_schema()),
        ("settingsSection", literal("hooks")),
        ("settingsScope", literal("workspace")),
    ])
    .strict()
}

/// The literal `settingsSection: "hooks"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewSettingsSection {
    /// `"hooks"`
    #[default]
    #[serde(rename = "hooks")]
    Hooks,
}

/// The literal `settingsScope: "workspace"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewSettingsScope {
    /// `"workspace"`
    #[default]
    #[serde(rename = "workspace")]
    Workspace,
}

/// The type inferred from [`present_workspace_hook_review_request_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentWorkspaceHookReviewRequest {
    /// The review flow.
    pub review_flow_id: String,
    /// The flow generation.
    pub generation: u64,
    /// The interaction.
    pub interaction_id: String,
    /// The session.
    pub session_id: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
    /// Always `"hooks"`.
    pub settings_section: WorkspaceHookReviewSettingsSection,
    /// Always `"workspace"`.
    pub settings_scope: WorkspaceHookReviewSettingsScope,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn digest(char: char) -> String {
        char.to_string().repeat(64)
    }

    fn request() -> Value {
        json!({
            "kind": "workspaceHookReview", "reviewFlowId": "f", "generation": 1,
            "interactionId": "i", "sessionId": "s", "taskId": "t", "runId": "r",
            "workspaceIdentity": "w", "workspaceLabel": "W", "bundleDigest": digest('a'),
            "createdAt": 1, "deadlineAt": 2,
            "sourceFiles": [{"path": "/w/zcode.json", "displayPath": "zcode.json", "editable": true}],
            "summary": {"eventCount": 1, "hookCount": 2, "pendingCount": 1},
            "items": [
                {"reviewItemId": "a", "event": "Stop", "type": "command", "displayName": "n",
                 "displayCommand": "c", "sourcePath": "/w/zcode.json", "resolvedTimeoutMs": 1,
                 "resolvedMaxOutputBytes": 1, "executionMode": "foreground",
                 "configuredEnabled": true, "editable": false, "trustState": "revoked"},
                {"reviewItemId": "b", "event": "Stop", "type": "process", "displayName": "n",
                 "displayCommand": "c", "sourcePath": "/w/zcode.json", "resolvedTimeoutMs": 1,
                 "resolvedMaxOutputBytes": 1, "executionMode": "background",
                 "configuredEnabled": true, "editable": false, "trustState": "trusted_persistent"}
            ],
            "warningCode": "workspace_hooks_execute_code"
        })
    }

    #[test]
    fn request_round_trips_and_checks_its_summary() {
        let schema = workspace_hook_review_request_payload_schema();
        let parsed = schema.parse(&request()).expect("valid request");
        let typed: WorkspaceHookReviewRequestPayload =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        let mut bad = request();
        bad["deadlineAt"] = json!(0);
        bad["summary"]["pendingCount"] = json!(2);
        bad["items"][1]["reviewItemId"] = json!("a");
        let error = schema.parse(&bad).expect_err("inconsistent request");
        let messages: Vec<&str> = error
            .issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect();
        assert_eq!(
            messages,
            [
                "deadlineAt must not precede createdAt",
                "pendingCount must match pending admission items",
                "review item ids must be unique"
            ]
        );
        assert_eq!(
            error.issues[0].to_json(),
            json!({"code": "custom", "path": ["deadlineAt"], "message": "deadlineAt must not precede createdAt"})
        );
    }

    #[test]
    fn decisions_and_revoke_targets_reject_duplicates() {
        assert!(
            workspace_hook_review_decision_schema()
                .safe_parse(&json!({"action": "trust_selected", "reviewItemIds": ["a", "b"]}))
                .success
        );
        assert!(
            !workspace_hook_review_decision_schema()
                .safe_parse(&json!({"action": "trust_selected", "reviewItemIds": ["a", "a"]}))
                .success
        );
        let target = json!({
            "sessionId": "s", "workspaceIdentity": "w", "bundleDigest": digest('b'),
            "hookDeclarationDigests": [digest('c'), digest('c')]
        });
        assert!(
            !workspace_hook_trust_revoke_target_schema()
                .safe_parse(&target)
                .success
        );
        let present = json!({
            "reviewFlowId": "f", "generation": 1, "interactionId": "i", "sessionId": "s",
            "workspaceIdentity": "w", "bundleDigest": digest('d'), "settingsSection": "hooks",
            "settingsScope": "workspace"
        });
        let parsed = present_workspace_hook_review_request_schema()
            .parse(&present)
            .expect("valid");
        let typed: PresentWorkspaceHookReviewRequest =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }
}
