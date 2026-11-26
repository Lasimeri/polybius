//! Port of `packages/shared/src/coding-plan-reset.ts` (a Z.ai account feature: Coding Plan quota
//! resets): data shapes only, no behaviour (PORTING.md section 7).
//!
//! `ZCodeProviderAccountAccess | ZCodeAccountAccess` is [`CodingPlanResetAccountAccess`]; the
//! `extends CodingPlanResetScopeRequest` interfaces repeat the scope fields.

use serde::{Deserialize, Serialize};

use crate::zcode_protocol::index::{ZCodeAccountAccess, ZCodeProviderAccountAccess};

/// Which quota window a reset applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CodingPlanResetType {
    /// `"FIVE_HOUR"`
    FiveHour,
    /// `"WEEK"`
    Week,
}

/// The registry's static access category, or the team scope resolved at the call boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CodingPlanResetAccountAccess {
    /// The provider's access category.
    Provider(ZCodeProviderAccountAccess),
    /// A resolved account access.
    Account(ZCodeAccountAccess),
}

/// The scope of a reset request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetScopeRequest {
    /// The preferred provider.
    pub preferred_provider_id: String,
    /// The registry's static access category, or the team scope resolved at the call boundary.
    pub account_access: CodingPlanResetAccountAccess,
}

/// A reset opportunity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetOpportunitySnapshot {
    /// When it expires (epoch milliseconds).
    pub expire_at: i64,
}

/// A used reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetHistorySnapshot {
    /// When it was used (epoch milliseconds).
    pub used_at: i64,
}

/// The reset status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetStatusSnapshot {
    /// Available five-hour resets.
    pub available_five_hour_resets: Vec<CodingPlanResetOpportunitySnapshot>,
    /// Available weekly resets.
    pub available_week_resets: Vec<CodingPlanResetOpportunitySnapshot>,
    /// The latest five-hour reset.
    pub latest_five_hour_reset_history: Option<CodingPlanResetHistorySnapshot>,
    /// The latest weekly reset.
    pub latest_week_reset_history: Option<CodingPlanResetHistorySnapshot>,
    /// Whether there is unread history.
    pub has_unread_history: bool,
}

/// A request for a reset opportunity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetOpportunityRequest {
    /// The preferred provider.
    pub preferred_provider_id: String,
    /// The account access.
    pub account_access: CodingPlanResetAccountAccess,
    /// The idempotency key.
    pub idempotency_key: String,
}

/// The answer to an opportunity request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetOpportunityResult {
    /// Whether an opportunity was granted.
    pub granted: bool,
    /// When to try again, `null` when not limited.
    pub next_try_at: Option<i64>,
}

/// A request to use a reset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanResetUseRequest {
    /// The preferred provider.
    pub preferred_provider_id: String,
    /// The account access.
    pub account_access: CodingPlanResetAccountAccess,
    /// The idempotency key.
    pub idempotency_key: String,
    /// Which window to reset.
    pub reset_type: CodingPlanResetType,
}

/// The answer to a use request (`{ used: true }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodingPlanResetUseResult {
    /// Always `true`.
    pub used: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn status_round_trips() {
        let value = json!({"availableFiveHourResets": [{"expireAt": 5}],
            "availableWeekResets": [], "latestFiveHourResetHistory": null,
            "latestWeekResetHistory": {"usedAt": 3}, "hasUnreadHistory": true});
        let typed: CodingPlanResetStatusSnapshot =
            serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        assert_eq!(
            serde_json::to_value(CodingPlanResetType::FiveHour).expect("serializes"),
            json!("FIVE_HOUR")
        );
    }
}
