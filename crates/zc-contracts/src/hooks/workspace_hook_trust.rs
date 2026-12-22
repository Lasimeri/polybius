//! Port of `apps/zcode-cli/packages/contracts/src/hooks/workspace-hook-trust.ts`: the trust
//! states of workspace hooks, their admission map, and the zod 3 schemas of the effective hook
//! state, the canonical hook entry, the bundle snapshot, the review flow and the security
//! revision.
//!
//! Differences from the TypeScript (lanes/q3/API.md, "workspace hook trust"):
//! - The canonical entry and bundle snapshot types are the structs of
//!   `zc_shared::workspace_hook_digest`, which builds the same JSON; the schemas that validate
//!   them are defined here.
//! - `deepFreeze` is ownership: [`create_workspace_hook_bundle_snapshot`] returns the parsed
//!   snapshot by value.
//! - `WORKSPACE_HOOK_STATE_ADMISSION_MAP` is [`workspace_hook_state_admission`] (a total match
//!   instead of a `satisfies Record`).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::{
    IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, discriminated_union, enum_, literal,
    number, object, string, union,
};

use crate::errors::index::{ContractsError, parse_as};

pub use zc_shared::workspace_hook_config::{
    WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION, WorkspaceHookCommandShell, WorkspaceHookConfigFileKind,
    WorkspaceHookEventName,
};
pub use zc_shared::workspace_hook_digest::{
    CanonicalWorkspaceHookEntryData as CanonicalWorkspaceHookEntry, CanonicalWorkspaceHookType,
    WorkspaceHookBundleHooksRoot, WorkspaceHookBundleSnapshotData as WorkspaceHookBundleSnapshot,
    WorkspaceHookBundleSourceFile, WorkspaceHookDigestAlgorithm,
};

/// How long a hook review waits for an answer: 10 minutes.
pub const WORKSPACE_HOOK_REVIEW_TIMEOUT_MS: i64 = 10 * 60 * 1000;

/// The field names of each hook configuration level (`WORKSPACE_HOOK_SCHEMA_FIELDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceHookSchemaFields {
    /// The hooks root.
    pub root: &'static [&'static str],
    /// A matcher group.
    pub matcher: &'static [&'static str],
    /// The event names.
    pub events: &'static [&'static str],
    /// A process hook.
    pub process: &'static [&'static str],
    /// A command hook.
    pub command: &'static [&'static str],
}

/// `WORKSPACE_HOOK_SCHEMA_FIELDS`.
pub const WORKSPACE_HOOK_SCHEMA_FIELDS: WorkspaceHookSchemaFields = WorkspaceHookSchemaFields {
    root: &["enabled", "timeoutMs", "maxOutputBytes", "events"],
    matcher: &["matcher", "hooks"],
    events: &WORKSPACE_HOOK_EVENT_NAMES,
    process: &[
        "type",
        "command",
        "enabled",
        "args",
        "timeoutMs",
        "statusMessage",
    ],
    command: &[
        "type",
        "command",
        "enabled",
        "async",
        "shell",
        "timeout",
        "timeoutMs",
        "statusMessage",
    ],
};

/// The hook event names, in declaration order.
const WORKSPACE_HOOK_EVENT_NAMES: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
];

/// Declares a string enum with its wire values, `ALL` in declaration order and `as_str`.
macro_rules! wire_enum {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $value:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$vdoc])* #[serde(rename = $value)] $variant,)+
        }

        impl $name {
            /// Every value in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant,)+];

            /// The wire string.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $value,)+
                }
            }

            /// The value of a wire string.
            pub fn from_wire(value: &str) -> Option<$name> {
                $name::ALL.iter().copied().find(|item| item.as_str() == value)
            }

            /// The wire strings in declaration order.
            fn wire_values() -> Vec<&'static str> {
                $name::ALL.iter().map(|item| item.as_str()).collect()
            }
        }
    };
}

wire_enum! {
    /// The trust state of a workspace hook bundle (`WorkspaceHookTrustState`).
    WorkspaceHookTrustState {
        /// No enabled workspace hooks.
        NotApplicable = "not_applicable",
        /// Waiting for the user's trust.
        PendingTrust = "pending_trust",
        /// Trusted and remembered.
        TrustedPersistent = "trusted_persistent",
        /// Blocked because the user did not trust it.
        BlockedUntrusted = "blocked_untrusted",
        /// Blocked by policy.
        BlockedPolicy = "blocked_policy",
        /// Trust was revoked.
        Revoked = "revoked",
        /// The declaration changed since it was trusted.
        StaleDigest = "stale_digest",
    }
}

wire_enum! {
    /// How a trust state is admitted (`WorkspaceHookAdmissionClass`).
    WorkspaceHookAdmissionClass {
        /// Nothing to admit.
        NotApplicable = "not_applicable",
        /// Admitted.
        Admitted = "admitted",
        /// Waiting.
        Pending = "pending",
        /// Blocked.
        Blocked = "blocked",
    }
}

wire_enum! {
    /// Why a hook bundle is in its state (`WorkspaceHookReasonCode`).
    WorkspaceHookReasonCode {
        /// No hook is enabled.
        NoEnabledHooks = "workspace_hooks_no_enabled_hooks",
        /// Nothing applies.
        NotApplicable = "workspace_hooks_not_applicable",
        /// Waiting for trust.
        PendingTrust = "workspace_hooks_pending_trust",
        /// Trusted and remembered.
        TrustedPersistent = "workspace_hooks_trusted_persistent",
        /// Blocked as untrusted.
        BlockedUntrusted = "workspace_hooks_blocked_untrusted",
        /// Blocked by policy.
        BlockedByPolicy = "workspace_hooks_blocked_by_policy",
        /// The policy requires trust given in advance.
        PolicyRequiresPretrust = "workspace_hooks_policy_requires_pretrust",
        /// A hook declaration changed.
        DeclarationChanged = "workspace_hook_declaration_changed",
        /// The bundle changed.
        BundleChanged = "workspace_hooks_bundle_changed",
        /// The host cannot ask for trust.
        RequireTrustCapableHost = "workspace_hooks_require_trust_capable_host",
        /// The review timed out.
        InteractionTimeout = "workspace_hooks_interaction_timeout",
        /// The trust store is corrupt.
        TrustStoreCorrupt = "workspace_hooks_trust_store_corrupt",
        /// The snapshot does not match.
        SnapshotMismatch = "workspace_hooks_snapshot_mismatch",
        /// The review was superseded.
        ReviewSuperseded = "workspace_hooks_review_superseded",
        /// Writing the configuration failed.
        ConfigWriteFailed = "workspace_hooks_config_write_failed",
        /// Reading the configuration failed (kept apart from a failed write, so a read failure
        /// is not reported as a write to retry).
        ConfigUnreadable = "workspace_hooks_config_unreadable",
        /// Rebuilding the configuration failed.
        ConfigRebuildFailed = "workspace_hooks_config_rebuild_failed",
        /// Trust was revoked.
        Revoked = "workspace_hooks_revoked",
        /// An execution field is unknown.
        UnknownExecutionField = "workspace_hooks_unknown_execution_field",
        /// The feature is off.
        FeatureDisabled = "workspace_hooks_feature_disabled",
    }
}

wire_enum! {
    /// The state of a review flow (`WorkspaceHookReviewFlowState.state`).
    WorkspaceHookReviewFlowStatus {
        /// Waiting for an answer.
        Pending = "pending",
        /// Answered.
        Resolved = "resolved",
        /// Replaced by a newer interaction.
        Superseded = "superseded",
        /// Cancelled.
        Cancelled = "cancelled",
        /// Timed out.
        TimedOut = "timed_out",
    }
}

/// `workspaceHookTrustStateSchema`.
pub fn workspace_hook_trust_state_schema() -> Schema {
    enum_(&WorkspaceHookTrustState::wire_values())
}

/// `workspaceHookAdmissionClassSchema`.
pub fn workspace_hook_admission_class_schema() -> Schema {
    enum_(&WorkspaceHookAdmissionClass::wire_values())
}

/// `workspaceHookReasonCodeSchema`.
pub fn workspace_hook_reason_code_schema() -> Schema {
    enum_(&WorkspaceHookReasonCode::wire_values())
}

/// `workspaceHookEventNameSchema`.
pub fn workspace_hook_event_name_schema() -> Schema {
    enum_(&WORKSPACE_HOOK_EVENT_NAMES)
}

/// `effectiveRunnable` of an admission entry: `false` or `"configured"` (runnable when the hook
/// is configured enabled).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceHookEffectiveRunnable {
    /// `false`.
    Never,
    /// `"configured"`.
    Configured,
}

/// One entry of `WORKSPACE_HOOK_STATE_ADMISSION_MAP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkspaceHookStateAdmission {
    /// The admission class.
    pub admission_class: WorkspaceHookAdmissionClass,
    /// Whether the state can run.
    pub effective_runnable: WorkspaceHookEffectiveRunnable,
    /// The reason code.
    pub reason_code: WorkspaceHookReasonCode,
}

/// `WORKSPACE_HOOK_STATE_ADMISSION_MAP[state]`.
pub const fn workspace_hook_state_admission(
    state: WorkspaceHookTrustState,
) -> WorkspaceHookStateAdmission {
    use WorkspaceHookAdmissionClass as A;
    use WorkspaceHookEffectiveRunnable as E;
    use WorkspaceHookReasonCode as R;
    let (admission_class, effective_runnable, reason_code) = match state {
        WorkspaceHookTrustState::NotApplicable => (A::NotApplicable, E::Never, R::NotApplicable),
        WorkspaceHookTrustState::PendingTrust => (A::Pending, E::Never, R::PendingTrust),
        WorkspaceHookTrustState::TrustedPersistent => {
            (A::Admitted, E::Configured, R::TrustedPersistent)
        }
        WorkspaceHookTrustState::BlockedUntrusted => (A::Blocked, E::Never, R::BlockedUntrusted),
        WorkspaceHookTrustState::BlockedPolicy => (A::Blocked, E::Never, R::BlockedByPolicy),
        WorkspaceHookTrustState::Revoked => (A::Pending, E::Never, R::Revoked),
        WorkspaceHookTrustState::StaleDigest => (A::Pending, E::Never, R::DeclarationChanged),
    };
    WorkspaceHookStateAdmission {
        admission_class,
        effective_runnable,
        reason_code,
    }
}

/// `/^[a-f0-9]{64}$/u`.
static SHA256_DIGEST: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[a-f0-9]{64}$", "u").expect("the sha256 digest pattern is valid")
});

fn non_empty_string_schema() -> Schema {
    string().trim().min(1)
}

fn sha256_digest_schema() -> Schema {
    string().regex(SHA256_DIGEST.clone())
}

fn positive_integer_schema() -> Schema {
    number().int().positive()
}

fn nonnegative_integer_schema() -> Schema {
    number().int().nonnegative()
}

/// A custom issue at the top-level `key`.
fn issue_at(key: &str, message: String) -> IssueSpec {
    IssueSpec::custom(message).path(vec![PathSegment::Key(key.to_string())])
}

/// The cross-field rules of [`workspace_hook_effective_state_schema`]: the admission class and
/// reason code follow the trust state, and nothing blocked or configured-disabled is runnable.
fn check_effective_state(state: &Value, context: &mut RefineCtx) {
    let Some(trust_state) = state
        .get("trustState")
        .and_then(Value::as_str)
        .and_then(WorkspaceHookTrustState::from_wire)
    else {
        return;
    };
    let expected = workspace_hook_state_admission(trust_state);
    let trust = trust_state.as_str();
    let effective_runnable = state.get("effectiveRunnable") == Some(&Value::Bool(true));
    if state.get("admissionClass").and_then(Value::as_str)
        != Some(expected.admission_class.as_str())
    {
        context.add_issue(issue_at(
            "admissionClass",
            format!(
                "admissionClass must be {} for {trust}",
                expected.admission_class.as_str()
            ),
        ));
    }
    if let Some(reason_code) = state.get("reasonCode")
        && reason_code.as_str() != Some(expected.reason_code.as_str())
    {
        context.add_issue(issue_at(
            "reasonCode",
            format!(
                "reasonCode must be {} for {trust}",
                expected.reason_code.as_str()
            ),
        ));
    }
    if expected.effective_runnable == WorkspaceHookEffectiveRunnable::Never && effective_runnable {
        context.add_issue(issue_at(
            "effectiveRunnable",
            format!("{trust} cannot be runnable"),
        ));
    }
    if state.get("configuredEnabled") != Some(&Value::Bool(true)) && effective_runnable {
        context.add_issue(issue_at(
            "effectiveRunnable",
            "a configured-disabled hook cannot be runnable".to_string(),
        ));
    }
}

/// `workspaceHookEffectiveStateSchema`.
pub fn workspace_hook_effective_state_schema() -> Schema {
    object([
        ("reviewItemId", non_empty_string_schema()),
        ("sourceRootEnabled", boolean()),
        ("declarationEnabled", boolean()),
        ("runtimeHooksEnabled", boolean()),
        ("configuredEnabled", boolean()),
        ("editable", boolean()),
        ("trustState", workspace_hook_trust_state_schema()),
        ("admissionClass", workspace_hook_admission_class_schema()),
        ("effectiveRunnable", boolean()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        ("bundleDigest", sha256_digest_schema().optional()),
        ("hookDeclarationDigest", sha256_digest_schema().optional()),
        ("sourcePaths", array(non_empty_string_schema())),
        ("reasonCode", workspace_hook_reason_code_schema().optional()),
    ])
    .strict()
    .super_refine(check_effective_state)
}

/// The type inferred from [`workspace_hook_effective_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookEffectiveState {
    /// The review item.
    pub review_item_id: String,
    /// Whether the hooks root of the source file is enabled.
    pub source_root_enabled: bool,
    /// Whether the declaration is enabled.
    pub declaration_enabled: bool,
    /// Whether runtime hooks are enabled.
    pub runtime_hooks_enabled: bool,
    /// Whether the hook is configured enabled.
    pub configured_enabled: bool,
    /// Whether the user can edit it.
    pub editable: bool,
    /// The trust state.
    pub trust_state: WorkspaceHookTrustState,
    /// The admission class.
    pub admission_class: WorkspaceHookAdmissionClass,
    /// Whether it runs.
    pub effective_runnable: bool,
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The bundle digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_digest: Option<String>,
    /// The declaration digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_declaration_digest: Option<String>,
    /// The declaring files.
    pub source_paths: Vec<String>,
    /// The reason code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<WorkspaceHookReasonCode>,
}

/// The fields every canonical entry has (`canonicalEntryBaseShape`), then `extra`.
fn canonical_entry_shape(extra: Vec<(&'static str, Schema)>) -> Vec<(&'static str, Schema)> {
    let mut shape = vec![
        ("reviewItemId", non_empty_string_schema()),
        ("event", workspace_hook_event_name_schema()),
        ("matcherIndex", nonnegative_integer_schema()),
        ("hookIndex", nonnegative_integer_schema()),
        ("sourceFileIndex", nonnegative_integer_schema()),
        ("sourceRelativePath", non_empty_string_schema()),
        ("matcher", string().nullable()),
        ("command", non_empty_string_schema()),
        ("resolvedTimeoutMs", positive_integer_schema()),
        ("resolvedMaxOutputBytes", positive_integer_schema()),
        ("statusMessage", non_empty_string_schema().optional()),
        ("sourceRootEnabled", boolean()),
        ("declarationEnabled", boolean()),
        ("runtimeHooksEnabled", boolean()),
        ("configuredEnabled", boolean()),
        ("editable", boolean()),
        ("declarationDigestAlgorithm", literal("sha256")),
        ("hookDeclarationDigest", sha256_digest_schema()),
    ];
    shape.extend(extra);
    shape
}

/// `canonicalWorkspaceHookEntrySchema`: a command or process hook, by `type`.
pub fn canonical_workspace_hook_entry_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object(canonical_entry_shape(vec![
                ("type", literal("command")),
                ("async", boolean().optional()),
                (
                    "shell",
                    union(vec![literal(true), non_empty_string_schema()]).optional(),
                ),
            ]))
            .strict(),
            object(canonical_entry_shape(vec![
                ("type", literal("process")),
                ("args", array(string()).optional()),
            ]))
            .strict(),
        ],
    )
}

/// `workspaceHookBundleSnapshotSchema`.
pub fn workspace_hook_bundle_snapshot_schema() -> Schema {
    let hooks_root = object([
        ("enabled", boolean().optional()),
        ("timeoutMs", number().finite().positive().optional()),
        ("maxOutputBytes", number().finite().positive().optional()),
    ])
    .strict();
    let source_file = object([
        ("canonicalPath", non_empty_string_schema()),
        ("baseDir", non_empty_string_schema()),
        ("discoveryOrder", nonnegative_integer_schema()),
        (
            "configFileKind",
            // The original's three values and this program's two file names (R-ROOT-1).
            enum_(&WorkspaceHookConfigFileKind::ALL.map(WorkspaceHookConfigFileKind::as_str)),
        ),
        ("explicitProjectConfig", boolean()),
        ("editable", boolean()),
        ("hooksRoot", hooks_root),
    ])
    .strict();
    object([
        (
            "schemaVersion",
            literal(WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION),
        ),
        ("workspaceIdentity", non_empty_string_schema()),
        ("discoveredAt", string().datetime()),
        ("sourceFiles", array(source_file)),
        ("hooks", array(canonical_workspace_hook_entry_schema())),
        ("digestAlgorithm", literal("sha256")),
        ("bundleDigest", sha256_digest_schema()),
    ])
    .strict()
}

/// `createWorkspaceHookBundleSnapshot(value)`: the snapshot `value` parses to (zod 3; the TS
/// throws on failure).
pub fn create_workspace_hook_bundle_snapshot(
    value: &Value,
) -> Result<WorkspaceHookBundleSnapshot, ContractsError> {
    parse_as(&workspace_hook_bundle_snapshot_schema(), value)
}

/// The cross-field rules of [`workspace_hook_review_flow_state_schema`].
fn check_review_flow(flow: &Value, context: &mut RefineCtx) {
    let created_at = flow.get("createdAt").and_then(Value::as_f64);
    let deadline_at = flow.get("deadlineAt").and_then(Value::as_f64);
    if let (Some(created_at), Some(deadline_at)) = (created_at, deadline_at)
        && deadline_at < created_at
    {
        context.add_issue(issue_at(
            "deadlineAt",
            "deadlineAt must not precede createdAt".to_string(),
        ));
    }
    let superseded = flow.get("state").and_then(Value::as_str) == Some("superseded");
    // `!flow.supersededByInteractionId`: absent or empty (the schema trims and requires one
    // character, so an empty string never reaches here after a passing parse).
    let has_replacement = flow
        .get("supersededByInteractionId")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty());
    if superseded && !has_replacement {
        context.add_issue(issue_at(
            "supersededByInteractionId",
            "superseded flow requires its replacement interaction id".to_string(),
        ));
    }
    if !superseded && has_replacement {
        context.add_issue(issue_at(
            "supersededByInteractionId",
            "only a superseded flow may reference a replacement interaction".to_string(),
        ));
    }
}

/// `workspaceHookReviewFlowStateSchema`.
pub fn workspace_hook_review_flow_state_schema() -> Schema {
    object([
        ("reviewFlowId", non_empty_string_schema()),
        ("generation", positive_integer_schema()),
        ("interactionId", non_empty_string_schema()),
        ("sessionId", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema()),
        ("bundleDigest", sha256_digest_schema()),
        (
            "state",
            enum_(&WorkspaceHookReviewFlowStatus::wire_values()),
        ),
        (
            "supersededByInteractionId",
            non_empty_string_schema().optional(),
        ),
        ("createdAt", nonnegative_integer_schema()),
        ("deadlineAt", nonnegative_integer_schema()),
    ])
    .strict()
    .super_refine(check_review_flow)
}

/// The type inferred from [`workspace_hook_review_flow_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewFlowState {
    /// The review flow.
    pub review_flow_id: String,
    /// The generation (from 1).
    pub generation: i64,
    /// The interaction.
    pub interaction_id: String,
    /// The session.
    pub session_id: String,
    /// The workspace.
    pub workspace_identity: String,
    /// The bundle digest.
    pub bundle_digest: String,
    /// The flow state.
    pub state: WorkspaceHookReviewFlowStatus,
    /// The interaction that replaced this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_interaction_id: Option<String>,
    /// Creation time, epoch ms.
    pub created_at: i64,
    /// Deadline, epoch ms.
    pub deadline_at: i64,
}

/// `workspaceHookSecurityRevisionSchema`.
pub fn workspace_hook_security_revision_schema() -> Schema {
    object([
        ("coordinatorEpoch", non_empty_string_schema()),
        ("counter", nonnegative_integer_schema()),
    ])
    .strict()
}

/// The type inferred from [`workspace_hook_security_revision_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookSecurityRevision {
    /// The coordinator epoch.
    pub coordinator_epoch: String,
    /// The counter within the epoch.
    pub counter: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn issues(schema: &Schema, value: &Value) -> Vec<(String, String)> {
        match zc_schema::zod3::parse(schema, value) {
            Ok(_) => Vec::new(),
            Err(error) => error
                .issues
                .iter()
                .map(|issue| (issue.path_string(), issue.message.clone()))
                .collect(),
        }
    }

    fn effective(trust: &str, admission: &str, runnable: bool, configured: bool) -> Value {
        json!({
            "reviewItemId": "r", "sourceRootEnabled": true, "declarationEnabled": true,
            "runtimeHooksEnabled": true, "configuredEnabled": configured, "editable": true,
            "trustState": trust, "admissionClass": admission, "effectiveRunnable": runnable,
            "sourcePaths": ["a"]
        })
    }

    #[test]
    fn admission_map_is_total_and_matches() {
        assert_eq!(WorkspaceHookTrustState::ALL.len(), 7);
        let trusted = workspace_hook_state_admission(WorkspaceHookTrustState::TrustedPersistent);
        assert_eq!(
            trusted.effective_runnable,
            WorkspaceHookEffectiveRunnable::Configured
        );
        let stale = workspace_hook_state_admission(WorkspaceHookTrustState::StaleDigest);
        assert_eq!(
            stale.reason_code,
            WorkspaceHookReasonCode::DeclarationChanged
        );
        assert_eq!(stale.admission_class, WorkspaceHookAdmissionClass::Pending);
    }

    #[test]
    fn effective_state_rules() {
        let schema = workspace_hook_effective_state_schema();
        assert!(
            issues(
                &schema,
                &effective("trusted_persistent", "admitted", true, true)
            )
            .is_empty()
        );
        let mut bad = effective("pending_trust", "admitted", true, false);
        bad["reasonCode"] = json!("workspace_hooks_revoked");
        assert_eq!(
            issues(&schema, &bad),
            vec![
                (
                    "admissionClass".to_string(),
                    "admissionClass must be pending for pending_trust".to_string()
                ),
                (
                    "reasonCode".to_string(),
                    "reasonCode must be workspace_hooks_pending_trust for pending_trust"
                        .to_string()
                ),
                (
                    "effectiveRunnable".to_string(),
                    "pending_trust cannot be runnable".to_string()
                ),
                (
                    "effectiveRunnable".to_string(),
                    "a configured-disabled hook cannot be runnable".to_string()
                ),
            ]
        );
    }

    #[test]
    fn review_flow_rules() {
        let schema = workspace_hook_review_flow_state_schema();
        let flow = json!({
            "reviewFlowId": "f", "generation": 1, "interactionId": "i", "sessionId": "s",
            "workspaceIdentity": "w", "bundleDigest": DIGEST, "state": "superseded",
            "createdAt": 10, "deadlineAt": 5
        });
        assert_eq!(
            issues(&schema, &flow),
            vec![
                (
                    "deadlineAt".to_string(),
                    "deadlineAt must not precede createdAt".to_string()
                ),
                (
                    "supersededByInteractionId".to_string(),
                    "superseded flow requires its replacement interaction id".to_string()
                ),
            ]
        );
    }

    #[test]
    fn bundle_snapshot_parses_into_the_shared_struct() {
        let snapshot = json!({
            "schemaVersion": 1, "workspaceIdentity": "w",
            "discoveredAt": "2026-11-25T12:00:00.000Z",
            "sourceFiles": [{
                "canonicalPath": "/w/zcode.json", "baseDir": "/w", "discoveryOrder": 0,
                "configFileKind": "zcode.json", "explicitProjectConfig": false, "editable": true,
                "hooksRoot": {"timeoutMs": 5000}
            }],
            "hooks": [{
                "reviewItemId": "r", "event": "PreToolUse", "matcherIndex": 0, "hookIndex": 0,
                "sourceFileIndex": 0, "sourceRelativePath": "zcode.json", "matcher": null,
                "command": "echo", "resolvedTimeoutMs": 5000, "resolvedMaxOutputBytes": 1024,
                "sourceRootEnabled": true, "declarationEnabled": true,
                "runtimeHooksEnabled": true, "configuredEnabled": true, "editable": true,
                "declarationDigestAlgorithm": "sha256", "hookDeclarationDigest": DIGEST,
                "type": "command", "shell": true
            }],
            "digestAlgorithm": "sha256", "bundleDigest": DIGEST
        });
        let parsed = create_workspace_hook_bundle_snapshot(&snapshot).expect("snapshot parses");
        assert_eq!(parsed.hooks.len(), 1);
        assert_eq!(parsed.hooks[0].event, WorkspaceHookEventName::PreToolUse);
        let mut bad = snapshot.clone();
        bad["bundleDigest"] = json!("ABC");
        assert!(create_workspace_hook_bundle_snapshot(&bad).is_err());
    }
}
