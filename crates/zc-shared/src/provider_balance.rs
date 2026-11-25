//! Port of `packages/shared/src/provider-balance.ts`: the account balance query protocol of
//! external API-key providers.
//!
//! Kept apart from the subscription / quota snapshots of the official Coding Plan / Start Plan:
//! external suppliers only report an account balance (DeepSeek, Moonshot, SiliconFlow, StepFun,
//! OpenRouter, Novita, ...), with no subscription period and no quota buckets; forcing them into
//! `UsageEntitlementSnapshot` would pollute the meaning of the official plans.
//!
//! The capability is an optional data plane: an unrecognised or unconfigured provider returns
//! `unsupported` / `not_configured` and does not block editing or using the provider.
//!
//! Fractional `number | null` amounts are `serde_json::Number` (written the JavaScript way).

use serde::{Deserialize, Serialize};
use serde_json::Number;
use zc_json::Maybe;

/// The outcome of a balance query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderBalanceStatus {
    /// `"ok"`
    Ok,
    /// `"unsupported"`
    Unsupported,
    /// `"not_configured"`
    NotConfigured,
    /// `"unauthorized"`
    Unauthorized,
    /// `"error"`
    Error,
}

/// A balance query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderBalanceRequest {
    /// The provider to query.
    pub provider_id: String,
}

/// One balance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderBalanceEntry {
    /// The balance label: the currency for multi-currency suppliers, the supplier name for
    /// single-account suppliers.
    pub label: String,
    /// The currency code (CNY / USD); `null` when the supplier gives none.
    pub unit: Option<String>,
    /// The available balance; `null` when the API returned none.
    pub remaining: Option<Number>,
    /// The total amount.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub total: Maybe<Number>,
    /// The used amount.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub used: Maybe<Number>,
    /// The availability the supplier reports; `false` when the balance is exhausted.
    pub is_available: bool,
}

/// The balances of one provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderBalanceSnapshot {
    /// The provider id.
    pub provider_id: String,
    /// The supplier's display name, from the provider configuration.
    pub provider_name: String,
    /// When the snapshot was made, epoch milliseconds.
    pub generated_at: i64,
    /// The outcome.
    pub status: ProviderBalanceStatus,
    /// A stable explanation code when the status is not `ok`. For diagnostics only; it never
    /// carries the API key, request headers or a full response body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The balances.
    pub balances: Vec<ProviderBalanceEntry>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn snapshot_round_trips_nulls_and_absent_fields() {
        let value = json!({
            "providerId": "deepseek",
            "providerName": "DeepSeek",
            "generatedAt": 1_700_000_000_000_i64,
            "status": "ok",
            "balances": [
                {"label": "CNY", "unit": "CNY", "remaining": 12.5, "total": null,
                 "isAvailable": true},
                {"label": "DeepSeek", "unit": null, "remaining": null, "used": 3,
                 "isAvailable": false}
            ]
        });
        let typed: ProviderBalanceSnapshot =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(typed.balances[0].total, Maybe::Null);
        assert_eq!(typed.balances[1].total, Maybe::Absent);
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
        assert_eq!(
            serde_json::to_value(ProviderBalanceStatus::NotConfigured).expect("serializes"),
            json!("not_configured")
        );
    }
}
