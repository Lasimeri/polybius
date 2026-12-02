//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-telemetry.ts` (101 lines):
//! the observability records of workspace hook trust, written through the existing Logger port.
//! This is a log record, not product telemetry, so it is ported (docs/PORTING.md section 7
//! concerns analytics sent elsewhere).
//!
//! Differences:
//! - `createHash("sha256")` is reached through
//!   `zc_shared::project_access_token::project_access_token_fingerprint`, the only SHA-256 hex
//!   function zc-core can call (it has no `ring` dependency); the computation is the same
//!   (SHA-256 of the UTF-8 text, lower-case hex). Request R-T7-1 asks for a general helper.
//! - The default parameter `fields = {}` is `Option<&WorkspaceHookTelemetryFields>`; truthiness
//!   checks of strings test for a non-empty string; lengths and cuts are UTF-16 units.
//! - The log context is a `LogContext` whose `event` and `module` are its own fields and the rest
//!   its `extra` map, in the TypeScript's key order.

use serde_json::{Map, Value, json};
use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookReasonCode;
use zc_contracts::logging::logger::{LogContext, Logger};

/// `WorkspaceHookTelemetryEvent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceHookTelemetryEvent {
    /// `workspace_hook.feature_disabled`
    FeatureDisabled,
    /// `workspace_hook.review_request_created`
    ReviewRequestCreated,
    /// `workspace_hook.trust_selected`
    TrustSelected,
    /// `workspace_hook.review_timeout`
    ReviewTimeout,
    /// `workspace_hook.review_superseded`
    ReviewSuperseded,
    /// `workspace_hook.snapshot_mismatch`
    SnapshotMismatch,
    /// `workspace_hook.policy_blocked`
    PolicyBlocked,
    /// `workspace_hook.trust_store_failure`
    TrustStoreFailure,
    /// `workspace_hook.toggle_failure`
    ToggleFailure,
    /// `workspace_hook.config_rebuild_failure`
    ConfigRebuildFailure,
    /// `workspace_hook.revoked`: revoke needs its own record; when a panel breaks after a revoke,
    /// the log must tell whether the revoke succeeded and whether a later failure belongs to the
    /// revoke or to a grant, or the search is slow.
    Revoked,
    /// `workspace_hook.stale_response`
    StaleResponse,
}

impl WorkspaceHookTelemetryEvent {
    /// The event name.
    pub const fn as_str(self) -> &'static str {
        match self {
            WorkspaceHookTelemetryEvent::FeatureDisabled => "workspace_hook.feature_disabled",
            WorkspaceHookTelemetryEvent::ReviewRequestCreated => {
                "workspace_hook.review_request_created"
            }
            WorkspaceHookTelemetryEvent::TrustSelected => "workspace_hook.trust_selected",
            WorkspaceHookTelemetryEvent::ReviewTimeout => "workspace_hook.review_timeout",
            WorkspaceHookTelemetryEvent::ReviewSuperseded => "workspace_hook.review_superseded",
            WorkspaceHookTelemetryEvent::SnapshotMismatch => "workspace_hook.snapshot_mismatch",
            WorkspaceHookTelemetryEvent::PolicyBlocked => "workspace_hook.policy_blocked",
            WorkspaceHookTelemetryEvent::TrustStoreFailure => "workspace_hook.trust_store_failure",
            WorkspaceHookTelemetryEvent::ToggleFailure => "workspace_hook.toggle_failure",
            WorkspaceHookTelemetryEvent::ConfigRebuildFailure => {
                "workspace_hook.config_rebuild_failure"
            }
            WorkspaceHookTelemetryEvent::Revoked => "workspace_hook.revoked",
            WorkspaceHookTelemetryEvent::StaleResponse => "workspace_hook.stale_response",
        }
    }
}

/// `WorkspaceHookTelemetryFields`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceHookTelemetryFields {
    /// The workspace (sent only as its SHA-256 summary).
    pub workspace_identity: Option<String>,
    /// The bundle digest (sent as its first 12 characters).
    pub bundle_digest: Option<String>,
    /// The declaration digest (sent as its first 12 characters).
    pub declaration_digest: Option<String>,
    /// The reason code.
    pub reason_code: Option<WorkspaceHookReasonCode>,
    /// The source.
    pub source: Option<String>,
    /// The action.
    pub action: Option<String>,
    /// The generation.
    pub generation: Option<i64>,
    /// The caller's error message must be passed through, or the original error is silently
    /// dropped at emit time and the log keeps only the reason code. Only the domain error's own
    /// short message: no command, script content or trust payload.
    pub error_message: Option<String>,
    /// Trust write diagnostics: when the store wrote fewer records than declarations were
    /// selected (and the accepted decision did not throw), the log cannot tell whether the
    /// request carried too few items or the write lost records. `request_item_count` /
    /// `request_enabled_count` are what the review request carried; `granted_record_count` what
    /// this write stored. A mismatch of the three is a silent loss.
    pub request_item_count: Option<i64>,
    /// See `request_item_count`.
    pub request_enabled_count: Option<i64>,
    /// See `request_item_count`.
    pub granted_record_count: Option<i64>,
    /// How many declarations a revoke removed (kept apart from `granted_record_count`).
    pub revoked_count: Option<i64>,
}

const MAX_TELEMETRY_ERROR_MESSAGE_LENGTH: i64 = 300;

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

/// `emitWorkspaceHookTelemetry`: workspace hook observability goes through the existing Logger
/// port. Only stable reasons, generations and summaries are sent: no command, script content,
/// path or trust payload.
pub fn emit_workspace_hook_telemetry(
    logger: Option<&dyn Logger>,
    event: WorkspaceHookTelemetryEvent,
    fields: Option<&WorkspaceHookTelemetryFields>,
) {
    let Some(logger) = logger else {
        return;
    };
    let default_fields = WorkspaceHookTelemetryFields::default();
    let fields = fields.unwrap_or(&default_fields);
    let mut extra = Map::new();
    if let Some(workspace_identity) = non_empty(&fields.workspace_identity) {
        extra.insert(
            "workspaceIdentityDigest".to_string(),
            json!(workspace_identity_summary(workspace_identity)),
        );
    }
    if let Some(bundle_digest) = non_empty(&fields.bundle_digest) {
        extra.insert(
            "bundleDigest".to_string(),
            json!(digest_summary(bundle_digest)),
        );
    }
    if let Some(declaration_digest) = non_empty(&fields.declaration_digest) {
        extra.insert(
            "declarationDigest".to_string(),
            json!(digest_summary(declaration_digest)),
        );
    }
    if let Some(reason_code) = fields.reason_code {
        extra.insert("reasonCode".to_string(), json!(reason_code.as_str()));
    }
    if let Some(source) = non_empty(&fields.source) {
        extra.insert("source".to_string(), json!(source));
    }
    if let Some(action) = non_empty(&fields.action) {
        extra.insert("action".to_string(), json!(action));
    }
    if let Some(generation) = fields.generation {
        extra.insert("generation".to_string(), json!(generation));
    }
    if let Some(error_message) = non_empty(&fields.error_message) {
        extra.insert(
            "errorMessage".to_string(),
            Value::String(zc_json::utf16::slice(
                error_message,
                0,
                MAX_TELEMETRY_ERROR_MESSAGE_LENGTH,
            )),
        );
    }
    let counts = [
        ("requestItemCount", fields.request_item_count),
        ("requestEnabledCount", fields.request_enabled_count),
        ("grantedRecordCount", fields.granted_record_count),
        ("revokedCount", fields.revoked_count),
    ];
    for (key, count) in counts {
        if let Some(count) = count {
            extra.insert(key.to_string(), json!(count));
        }
    }
    let context = LogContext {
        event: Some(event.as_str().to_string()),
        module: Some("workspace_hook_trust".to_string()),
        extra,
        ..LogContext::default()
    };
    logger.info("Workspace Hook Trust telemetry", Some(&context));
}

/// `digestSummary`: the first 12 characters.
pub fn digest_summary(value: &str) -> String {
    if zc_json::utf16::len(value) <= 12 {
        value.to_string()
    } else {
        zc_json::utf16::slice(value, 0, 12)
    }
}

/// `workspaceIdentitySummary`: the first 12 hex digits of the SHA-256 of a workspace identity.
///
/// In this implementation the identity is an absolute path, and telemetry must neither upload
/// the full workspace path nor record a source path, so every text that enters telemetry (a
/// domain error's message included) goes through this first instead of relying on filtering
/// downstream.
pub fn workspace_identity_summary(value: &str) -> String {
    let digest = zc_shared::project_access_token::project_access_token_fingerprint(value);
    digest[..12].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;
    use std::sync::{Arc, Mutex};

    // Every expected value below was printed by the original (lanes/t7/batch1_probe.ts).

    #[derive(Default)]
    struct Recorder {
        infos: Mutex<Vec<(String, Value)>>,
    }

    impl Logger for Recorder {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, message: &str, context: Option<&LogContext>) {
            let context = serde_json::to_value(context).expect("the context serializes");
            self.infos
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((message.to_string(), context));
        }
        fn warn(&self, _message: &str, _context: Option<&LogContext>) {}
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Recorder::default())
        }
    }

    #[test]
    fn summaries_hide_the_identity_and_shorten_digests() {
        assert_eq!(
            workspace_identity_summary("local:/workspace"),
            "d51c68a1a7b3"
        );
        assert_eq!(digest_summary("abc"), "abc");
        assert_eq!(digest_summary("0123456789abcdef"), "0123456789ab");
    }

    #[test]
    fn records_carry_summaries_and_skip_empty_fields() {
        let recorder = Recorder::default();
        emit_workspace_hook_telemetry(
            Some(&recorder),
            WorkspaceHookTelemetryEvent::Revoked,
            Some(&WorkspaceHookTelemetryFields {
                workspace_identity: Some("local:/workspace".to_string()),
                bundle_digest: Some("c".repeat(64)),
                declaration_digest: Some("short".to_string()),
                reason_code: Some(WorkspaceHookReasonCode::Revoked),
                source: Some(String::new()),
                action: Some("revoke".to_string()),
                generation: Some(0),
                error_message: Some("e".repeat(310)),
                revoked_count: Some(2),
                ..WorkspaceHookTelemetryFields::default()
            }),
        );
        emit_workspace_hook_telemetry(
            Some(&recorder),
            WorkspaceHookTelemetryEvent::FeatureDisabled,
            None,
        );
        emit_workspace_hook_telemetry(None, WorkspaceHookTelemetryEvent::Revoked, None);
        let infos = recorder
            .infos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let expected = vec![
            (
                "Workspace Hook Trust telemetry".to_string(),
                json!({
                    "event": "workspace_hook.revoked",
                    "module": "workspace_hook_trust",
                    "workspaceIdentityDigest": "d51c68a1a7b3",
                    "bundleDigest": "cccccccccccc",
                    "declarationDigest": "short",
                    "reasonCode": "workspace_hooks_revoked",
                    "action": "revoke",
                    "generation": 0,
                    "errorMessage": "e".repeat(300),
                    "revokedCount": 2
                }),
            ),
            (
                "Workspace Hook Trust telemetry".to_string(),
                json!({"event": "workspace_hook.feature_disabled", "module": "workspace_hook_trust"}),
            ),
        ];
        assert_eq!(infos.len(), expected.len());
        for ((message, context), (expected_message, expected_context)) in
            infos.iter().zip(&expected)
        {
            assert_eq!(message, expected_message);
            assert_eq!(
                zc_json::stringify::to_string(context),
                zc_json::stringify::to_string(expected_context)
            );
        }
    }
}
