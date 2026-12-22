//! Port of `apps/zcode-cli/packages/adapters/src/model/workflow-model-failure-policy.ts` (211
//! lines): the model failure policy inside a workflow.
//!
//! The classifier answers "does the main conversation retry automatically"; this table answers
//! "does the workflow stop and ask a person". The two disagree on 3008 / 3009 / 3010
//! (concurrency limits), which is why this module exists: workflow subagents and tool requests
//! hold an unbounded retry budget, and for them only deterministic errors that a person must
//! fix stop the run; everything else (unknown business codes the classifier calls terminal,
//! TLS, 5xx) retries inside, with the stall notice as the escape hatch. The runner's retry gate
//! and the bootstrap driver share this one function.
//!
//! The adapter error is read by shape from its JSON record (`name`, `code`, `message`,
//! `context`), directly or one `cause` deep; `Date.now()` is the `now_wall_ms` argument.

use serde_json::{Map, Value};
use zc_contracts::model::index::{ModelErrorCode, ModelFailureReason, ModelRetryBudget};

use super::failure_classifier::{ClassifiedModelFailure, is_retryable_failure};
use super::retry_budget::is_unbounded_retry_budget;

/// `WorkflowProviderStopKind`: the key the notice text table selects a sentence by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowProviderStopKind {
    /// `auth`.
    Auth,
    /// `not_configured`.
    NotConfigured,
    /// `model_unavailable`.
    ModelUnavailable,
    /// `invalid_request`.
    InvalidRequest,
    /// `quota`.
    Quota,
    /// `other`.
    Other,
}

/// The quota business codes (a row of the stop set). Kept apart from the classifier's
/// TERMINAL_RATE_LIMIT_MAPPING on purpose: that table decides that the main conversation does
/// not retry, this one that the workflow stops for a quota reset or top-up. 1005 is
/// invalid_request in the classifier, so the code is checked before the reason.
pub const WORKFLOW_QUOTA_PROVIDER_CODES: [&str; 18] = [
    "1005",
    "1308",
    "1310",
    "1313",
    "1316",
    "1317",
    "1318",
    "1319",
    "1320",
    "1321",
    "2056",
    "20097",
    "insufficient_quota",
    "credit_balance_exhausted",
    "organization_spend_limit_exceeded",
    "project_spend_limit_exceeded",
    "organization_usage_limit_exceeded",
    "exceeded_current_quota_error",
];

/// The "provider not set up / invalid selection" family of error codes.
const NOT_CONFIGURED_ERROR_CODES: [ModelErrorCode; 5] = [
    ModelErrorCode::ProviderNotFound,
    ModelErrorCode::ProviderNotConfigured,
    ModelErrorCode::ModelConfigMissing,
    ModelErrorCode::InvalidModelSelection,
    ModelErrorCode::ModelRequestAuthMissing,
];

/// `WorkflowModelFailurePolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowModelFailurePolicy {
    /// `retry`.
    Retry,
    /// `stop` with its kind.
    Stop(WorkflowProviderStopKind),
    /// Reached only after core compaction failed: the node fails with `ContextLimit`.
    ContextExceeded,
    /// `cancelled`.
    Cancelled,
}

/// `resolveWorkflowModelFailurePolicy`. The order matters: cancellation first (not an error);
/// quota by code before reason; then by reason and code; everything else retries.
pub fn resolve_workflow_model_failure_policy(
    code: ModelErrorCode,
    reason: ModelFailureReason,
    provider_code: Option<&str>,
) -> WorkflowModelFailurePolicy {
    use WorkflowModelFailurePolicy as P;
    use WorkflowProviderStopKind as K;
    if reason == ModelFailureReason::Cancelled {
        return P::Cancelled;
    }
    if provider_code.is_some_and(|c| WORKFLOW_QUOTA_PROVIDER_CODES.contains(&c)) {
        return P::Stop(K::Quota);
    }
    if reason == ModelFailureReason::AuthFailed {
        return P::Stop(K::Auth);
    }
    if reason == ModelFailureReason::ProviderNotConfigured
        || NOT_CONFIGURED_ERROR_CODES.contains(&code)
    {
        return P::Stop(K::NotConfigured);
    }
    if code == ModelErrorCode::ModelNotFound {
        return P::Stop(K::ModelUnavailable);
    }
    if reason == ModelFailureReason::ContextExceeded {
        return P::ContextExceeded;
    }
    // "Invalid request" means only a provider rejection of the request (3001, HTTP 400 / 422).
    // invalid_model_response is invalid_request in the classifier too, but it is a response
    // parse failure: asking again may well work, so it retries.
    if reason == ModelFailureReason::InvalidRequest && code != ModelErrorCode::InvalidModelResponse
    {
        return P::Stop(K::InvalidRequest);
    }
    P::Retry
}

/// `retryAllowedByFailurePolicy`: a bounded budget reads the classifier's `retryable` as before;
/// an unbounded budget (workflow traffic) reads the policy table.
pub fn retry_allowed_by_failure_policy(
    failure: &ClassifiedModelFailure,
    retry_budget: Option<ModelRetryBudget>,
    provider_code: Option<&str>,
) -> bool {
    if !is_unbounded_retry_budget(retry_budget) {
        return is_retryable_failure(failure);
    }
    resolve_workflow_model_failure_policy(failure.code, failure.reason, provider_code)
        == WorkflowModelFailurePolicy::Retry
}

/// `WorkflowModelFailureInspection`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowModelFailureInspection {
    /// `policy`.
    pub policy: WorkflowModelFailurePolicy,
    /// The contracts `ModelFailureReason` value.
    pub reason: String,
    /// `providerCode`.
    pub provider_code: Option<String>,
    /// `providerId`.
    pub provider_id: Option<String>,
    /// `modelId`.
    pub model_id: Option<String>,
    /// The adapter error's message (the provider's text under a mapped business code).
    pub raw_message: Option<String>,
    /// For a quota stop with a provider Retry-After: the reset time (epoch ms).
    pub reset_at: Option<f64>,
}

/// `inspectWorkflowModelFailure`: `None` when the error is not a model layer error.
pub fn inspect_workflow_model_failure(
    error: &Value,
    now_wall_ms: i64,
) -> Option<WorkflowModelFailureInspection> {
    let found =
        read_adapter_error(error).or_else(|| error.get("cause").and_then(read_adapter_error))?;
    let (context, code, message) = found;
    let reason = string_value(context.get("reason"))?;
    let provider_code = code_value(context.get("providerCode"));
    let code: Option<ModelErrorCode> = serde_json::from_value(Value::String(code)).ok();
    let reason_value: Option<ModelFailureReason> =
        serde_json::from_value(Value::String(reason.clone())).ok();
    // An unknown code or reason string matches no row of the table: the policy is retry.
    let policy = match (code, reason_value) {
        (Some(code), Some(reason)) => {
            resolve_workflow_model_failure_policy(code, reason, provider_code.as_deref())
        }
        (None, Some(reason)) => resolve_workflow_model_failure_policy(
            ModelErrorCode::ModelRequestFailed,
            reason,
            provider_code.as_deref(),
        ),
        _ => WorkflowModelFailurePolicy::Retry,
    };
    let retry_after_ms = context.get("retryAfterMs").and_then(Value::as_f64);
    Some(WorkflowModelFailureInspection {
        reset_at: match (policy, retry_after_ms) {
            (WorkflowModelFailurePolicy::Stop(WorkflowProviderStopKind::Quota), Some(ms))
                if ms.is_finite() && ms > 0.0 =>
            {
                Some(now_wall_ms as f64 + ms)
            }
            _ => None,
        },
        policy,
        reason,
        provider_code,
        provider_id: string_value(context.get("providerId")),
        model_id: string_value(context.get("modelId")),
        raw_message: (!message.is_empty()).then_some(message),
    })
}

fn read_adapter_error(error: &Value) -> Option<(Map<String, Value>, String, String)> {
    let record = error.as_object()?;
    if record.get("name").and_then(Value::as_str) != Some("AiSdkModelAdapterError") {
        return None;
    }
    Some((
        record
            .get("context")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        record
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        record
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    ))
}

fn string_value(value: Option<&Value>) -> Option<String> {
    value?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// A provider business code may be a number (the body as sent) or a string; one string key.
fn code_value(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| zc_json::number::to_js_string(n.trunc())),
        other => string_value(Some(other)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn quota_codes_stop_before_the_reason_and_unknowns_retry() {
        let error = json!({
            "name": "AiSdkModelAdapterError", "code": "model_request_failed", "message": "quota",
            "context": {"reason": "invalid_request", "providerCode": 1005, "retryAfterMs": 1000},
        });
        let inspection = inspect_workflow_model_failure(&error, 10)
            .unwrap_or_else(|| panic!("an adapter error is inspected"));
        assert_eq!(
            inspection.policy,
            WorkflowModelFailurePolicy::Stop(WorkflowProviderStopKind::Quota)
        );
        assert_eq!(inspection.reset_at, Some(1010.0));
        assert_eq!(
            resolve_workflow_model_failure_policy(
                ModelErrorCode::InvalidModelResponse,
                ModelFailureReason::InvalidRequest,
                None
            ),
            WorkflowModelFailurePolicy::Retry
        );
    }
}
