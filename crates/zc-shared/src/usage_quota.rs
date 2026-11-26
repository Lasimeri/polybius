//! Port of `packages/shared/src/usage-quota.ts`: the plain types of the Coding Plan quota.
//!
//! Split out of usage-stats.ts: once the MCP quota was added that file exceeded the oxlint
//! max-lines (400) gate, and the quota is a group of types that can be described on its own (it
//! does not depend on the statistics aggregates); split out, both sides stay inside the gate.
//! This file depends only on itself; usage-stats.ts imports and re-exports it one way, so there
//! is no cycle.
//!
//! Z.ai account feature (`zai?`): data shapes only. Epoch timestamps are `i64` milliseconds;
//! amounts and percentages are JavaScript numbers (`f64`, printed in their JavaScript form).

use serde::{Deserialize, Serialize};

use crate::zcode_task_types_core::{js_number, js_number_opt, literal_tag, tagged_union};

/// A quota snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageQuotaSnapshot {
    /// The plan level.
    pub level: Option<String>,
    /// The limits.
    pub limits: Vec<UsageQuotaLimit>,
}

/// One quota limit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageQuotaLimit {
    /// The limit type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The Start Plan server quota bucket and its period identity; period times are
    /// milliseconds, used to deduplicate reminders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_id: Option<String>,
    /// The user plan id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_plan_id: Option<String>,
    /// The period start (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_start: Option<i64>,
    /// The period end (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_end: Option<i64>,
    /// The period type of the entitlement it belongs to, such as daily / one_time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    /// The meter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meter: Option<String>,
    /// The unit type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_type: Option<String>,
    /// The plan identity of the Start Plan bucket, only used by the settings page to group by
    /// plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    /// The unit.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub unit: Option<f64>,
    /// The number.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub number: Option<f64>,
    /// The usage.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub usage: Option<f64>,
    /// The current value.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub current_value: Option<f64>,
    /// The remaining amount.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub remaining: Option<f64>,
    /// The percentage.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub percentage: Option<f64>,
    /// The next reset time (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_reset_time: Option<i64>,
    /// The usage per model.
    pub usage_details: Vec<UsageQuotaUsageDetail>,
}

/// The usage of one model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageQuotaUsageDetail {
    /// The model code.
    pub model_code: String,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The usage.
    #[serde(with = "js_number")]
    pub usage: f64,
}

/// The synthetic value of `aggregate.type`.
///
/// TOKENS_LIMIT / TIME_LIMIT are not reused: `isSameLimitCategory` treats TIME_LIMIT as the same
/// category as the tool quota, which would let the existing findCodingPlanQuotaLimit lookup hit
/// the MCP aggregate quota by mistake.
pub const MCP_USAGE_QUOTA_LIMIT_TYPE: &str = "MCP_USAGE_LIMIT";

crate::wire_string_enum! {
    /// The provider family of an MCP quota scope.
    pub enum UsageMcpQuotaProviderFamily {
        /// `"zai"`
        Zai = "zai",
        /// `"bigmodel"`
        Bigmodel = "bigmodel",
    }
}

literal_tag!(
    /// `targetType: "PERSONAL"`.
    UsageMcpQuotaPersonalTarget => "PERSONAL"
);
literal_tag!(
    /// `targetType: "TEAM"`.
    UsageMcpQuotaTeamTarget => "TEAM"
);

/// The personal Coding Plan connection of an MCP quota.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMcpQuotaPersonalScope {
    /// The provider family.
    pub provider_family: UsageMcpQuotaProviderFamily,
    /// `"PERSONAL"`.
    pub target_type: UsageMcpQuotaPersonalTarget,
}

/// The team Coding Plan connection of an MCP quota.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMcpQuotaTeamScope {
    /// The provider family.
    pub provider_family: UsageMcpQuotaProviderFamily,
    /// `"TEAM"`.
    pub target_type: UsageMcpQuotaTeamTarget,
    /// The organization id.
    pub organization_id: String,
    /// The project id.
    pub project_id: String,
}

tagged_union! {
    /// The Coding Plan connection the MCP quota belongs to, so the UI can tell whether it may
    /// show under the current provider tab.
    pub enum UsageMcpQuotaScope ("targetType") {
        /// `targetType: "PERSONAL"`.
        Personal(UsageMcpQuotaPersonalScope) = "PERSONAL",
        /// `targetType: "TEAM"`.
        Team(UsageMcpQuotaTeamScope) = "TEAM",
    }
}

/// The MCP quota snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMcpQuotaSnapshot {
    /// The server `server_time` in milliseconds (the endpoint returns Unix seconds).
    pub server_time: i64,
    /// The plan level.
    pub level: Option<String>,
    /// The connection scope.
    pub scope: UsageMcpQuotaScope,
    /// The equivalent of the server `total_usage` (total used / total quota / total
    /// remaining), so the existing quota bar / quota card display logic is reused directly.
    /// Note that percentage keeps the quota endpoint's meaning: the **used share**; the display
    /// side inverts it into the remaining share.
    pub aggregate: UsageQuotaLimit,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn mcp_snapshot_round_trips_in_declaration_order() {
        let value = json!({
            "serverTime": 1_700_000_000_000_i64,
            "level": null,
            "scope": {
                "providerFamily": "zai",
                "targetType": "TEAM",
                "organizationId": "o",
                "projectId": "p"
            },
            "aggregate": {
                "type": MCP_USAGE_QUOTA_LIMIT_TYPE,
                "usage": 12,
                "percentage": 12.5,
                "usageDetails": [{"modelCode": "m", "usage": 3}]
            }
        });
        let typed: UsageMcpQuotaSnapshot =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert!(matches!(typed.scope, UsageMcpQuotaScope::Team(_)));
        assert_eq!(
            serde_json::to_string(&typed).expect("serializes"),
            serde_json::to_string(&value).expect("serializes")
        );
        let personal: UsageMcpQuotaScope =
            serde_json::from_value(json!({"providerFamily": "bigmodel", "targetType": "PERSONAL"}))
                .expect("personal");
        assert!(matches!(personal, UsageMcpQuotaScope::Personal(_)));
    }
}
