//! Port of `apps/zcode-cli/packages/adapters/src/model/failure-provider-business-codes.ts` (402
//! lines): the failure mapping of provider business codes.
//!
//! The table is the original's `Map` in insertion order; the four `for` loops that add the
//! shared mappings follow it as rows. Lookups are by exact code.

use std::sync::OnceLock;

use serde_json::Value;
use zc_contracts::model::index::{
    ModelErrorCode as E, ModelFailureReason as R, ModelRetryReason as T,
};

use super::failure_inspection::{is_network_failure, is_timeout_failure};
use super::model_execution::ProviderBusinessError;

/// `ProviderBusinessCodeMapping`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderBusinessCodeMapping {
    /// `code`.
    pub code: E,
    /// `reason`.
    pub reason: R,
    /// `retryReason`.
    pub retry_reason: T,
    /// `retryable`.
    pub retryable: bool,
}

const fn m(code: E, reason: R, retry_reason: T, retryable: bool) -> ProviderBusinessCodeMapping {
    ProviderBusinessCodeMapping {
        code,
        reason,
        retry_reason,
        retryable,
    }
}

// Some OpenAI-compatible providers wrap a recoverable upstream network fault in a business code.
const PROVIDER_NETWORK_BUSINESS_CODES: [&str; 1] = ["1234"];
const PROVIDER_INTERNAL_NETWORK_MESSAGES: [&str; 3] = [
    "500 internal network error",
    "internal network error",
    "internal network failure",
];

const TERMINAL_RATE_LIMIT_MAPPING: ProviderBusinessCodeMapping =
    m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false);
const TERMINAL_BUSINESS_MAPPING: ProviderBusinessCodeMapping =
    m(E::ModelRequestFailed, R::Unknown, T::NetworkError, false);
const RETRYABLE_RATE_LIMIT_MAPPING: ProviderBusinessCodeMapping =
    m(E::ModelRateLimited, R::RateLimited, T::RateLimited, true);
const RETRYABLE_OVERLOAD_MAPPING: ProviderBusinessCodeMapping = m(
    E::ModelRequestFailed,
    R::ProviderOverloaded,
    T::ProviderOverloaded,
    true,
);

fn provider_business_code_mappings() -> &'static Vec<(&'static str, ProviderBusinessCodeMapping)> {
    static MAPPINGS: OnceLock<Vec<(&'static str, ProviderBusinessCodeMapping)>> = OnceLock::new();
    MAPPINGS.get_or_init(|| {
        let mut rows = vec![
            (
                "500",
                m(E::ModelRequestFailed, R::ServerError, T::ServerError, true),
            ),
            (
                "1006",
                m(
                    E::ProviderNotConfigured,
                    R::AuthFailed,
                    T::AuthRefresh,
                    false,
                ),
            ),
            (
                "1005",
                m(
                    E::ModelRequestFailed,
                    R::InvalidRequest,
                    T::NetworkError,
                    false,
                ),
            ),
            (
                "3006",
                m(E::ModelNotFound, R::InvalidRequest, T::NetworkError, false),
            ),
            (
                "3001",
                m(
                    E::InvalidModelRequest,
                    R::InvalidRequest,
                    T::NetworkError,
                    false,
                ),
            ),
            (
                "3007",
                m(E::InvalidModelRequest, R::AuthFailed, T::AuthRefresh, false),
            ),
            // 3008 / 3009 / 3010: concurrency limits, like quota exhaustion 1005 but shown as the
            // upgrade banner instead of a quota refresh.
            (
                "3008",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            (
                "3009",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            // 3010: the current model's concurrency limit; a rate limit without automatic retry,
            // the UI offers to switch model or upgrade.
            (
                "3010",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            // The recoverable errors of the BigModel documentation are listed explicitly; 1261 is
            // the context window; long-term quota, plan permission, fair use limits and codes the
            // provider marks terminal end explicitly, so the generic 429 fallback never retries
            // them.
            (
                "1120",
                m(E::ModelRequestFailed, R::ServerError, T::ServerError, true),
            ),
            (
                "1230",
                m(E::ModelRequestFailed, R::ServerError, T::ServerError, true),
            ),
            (
                "1234",
                m(
                    E::ModelRequestFailed,
                    R::NetworkError,
                    T::NetworkError,
                    true,
                ),
            ),
            (
                "1261",
                m(
                    E::ModelContextExceeded,
                    R::ContextExceeded,
                    T::NetworkError,
                    false,
                ),
            ),
            (
                "1113",
                m(E::ModelRequestFailed, R::Unknown, T::NetworkError, false),
            ),
            (
                "1302",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, true),
            ),
            (
                "1303",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, true),
            ),
            (
                "1305",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, true),
            ),
            (
                "1304",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            (
                "1308",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            (
                "1309",
                m(E::ModelRequestFailed, R::Unknown, T::NetworkError, false),
            ),
            (
                "1310",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            (
                "1311",
                m(E::ModelRequestFailed, R::Unknown, T::NetworkError, false),
            ),
            (
                "1312",
                m(
                    E::ModelRequestFailed,
                    R::ProviderOverloaded,
                    T::ProviderOverloaded,
                    true,
                ),
            ),
            (
                "1313",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, false),
            ),
            (
                "3002",
                m(E::ModelRateLimited, R::RateLimited, T::RateLimited, true),
            ),
            (
                "2007",
                m(E::ModelRequestFailed, R::ServerError, T::ServerError, true),
            ),
        ];
        // These codes come from the providers' documentation and mean the user must top up,
        // change plan or wait for a long-term quota reset. Only codes the AI SDK or an existing
        // ProviderBusinessError exposes are read; insufficient_quota once fell into the generic
        // 429 retry, and its terminal meaning cannot depend on the Retry-After duration.
        for code in [
            "insufficient_quota",
            "credit_balance_exhausted",
            "organization_spend_limit_exceeded",
            "project_spend_limit_exceeded",
            "organization_usage_limit_exceeded",
            "exceeded_current_quota_error",
            "2056",
            "20097",
            "1316",
            "1317",
            "1318",
            "1319",
            "1320",
            "1321",
        ] {
            set(&mut rows, code, TERMINAL_RATE_LIMIT_MAPPING);
        }
        for code in ["1008", "1314", "1315"] {
            set(&mut rows, code, TERMINAL_BUSINESS_MAPPING);
        }
        for code in ["rate_limit_reached_error", "rate_limit_error"] {
            set(&mut rows, code, RETRYABLE_RATE_LIMIT_MAPPING);
        }
        for code in ["engine_overloaded_error", "overloaded_error"] {
            set(&mut rows, code, RETRYABLE_OVERLOAD_MAPPING);
        }
        rows
    })
}

/// `Map.set`: replaces an existing key in place, else appends.
fn set(
    rows: &mut Vec<(&'static str, ProviderBusinessCodeMapping)>,
    code: &'static str,
    mapping: ProviderBusinessCodeMapping,
) {
    match rows.iter_mut().find(|(key, _)| *key == code) {
        Some(row) => row.1 = mapping,
        None => rows.push((code, mapping)),
    }
}

/// `getProviderBusinessCodeMapping`.
pub fn get_provider_business_code_mapping(
    provider_code: &str,
) -> Option<ProviderBusinessCodeMapping> {
    provider_business_code_mappings()
        .iter()
        .find(|(key, _)| *key == provider_code)
        .map(|(_, mapping)| *mapping)
}

/// `isRetryableProviderBusinessNetworkFailure`.
pub fn is_retryable_provider_business_network_failure(
    error: &ProviderBusinessError,
    provider_code: Option<&str>,
) -> bool {
    if let Some(code) = provider_code.filter(|c| !c.is_empty()) {
        // The AI SDK's SSE error chunk wraps a low-level ECONNRESET in providerCode. It is still
        // a transport disconnect and keeps the network retry meaning, never unknown.
        if is_network_failure(Some(code)) || PROVIDER_NETWORK_BUSINESS_CODES.contains(&code) {
            return true;
        }
        let normalized_code = code.to_lowercase();
        if normalized_code == "network_error" || normalized_code == "network_error_retryable" {
            return true;
        }
    }
    is_provider_business_internal_network_failure(error)
}

/// `isRetryableProviderBusinessTimeoutFailure`: a headers or body timeout wrapped in
/// providerCode has no business meaning and keeps the ordinary retryable timeout meaning.
pub fn is_retryable_provider_business_timeout_failure(
    error: &ProviderBusinessError,
    provider_code: Option<&str>,
    status_code: Option<f64>,
) -> bool {
    is_timeout_failure(
        &error.to_json(),
        provider_code,
        status_code
            .or(error.status_code.map(f64::from))
            .or(error.response_status.map(f64::from)),
    )
}

fn is_provider_business_internal_network_failure(error: &ProviderBusinessError) -> bool {
    let summary_error = error
        .response_body_summary
        .as_ref()
        .and_then(|summary| summary.get("error"));
    if normalize_provider_message(summary_error.and_then(|e| e.get("type"))).as_deref()
        != Some("api_error")
    {
        return false;
    }
    let message = Value::String(error.provider_message.clone());
    let normalized_message = normalize_provider_message(Some(&message))
        .or_else(|| normalize_provider_message(summary_error.and_then(|e| e.get("message"))));
    normalized_message.is_some_and(|m| PROVIDER_INTERNAL_NETWORK_MESSAGES.contains(&m.as_str()))
}

fn normalize_provider_message(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim().to_lowercase();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_codes_with_the_later_sets_applied() {
        assert_eq!(
            get_provider_business_code_mapping("1302").map(|m| m.retryable),
            Some(true)
        );
        assert_eq!(
            get_provider_business_code_mapping("insufficient_quota"),
            Some(TERMINAL_RATE_LIMIT_MAPPING)
        );
        assert_eq!(get_provider_business_code_mapping("9999"), None);
        assert_eq!(provider_business_code_mappings().len(), 26 + 14 + 3 + 2 + 2);
    }
}
