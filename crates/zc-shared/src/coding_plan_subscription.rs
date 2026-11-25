//! Port of `packages/shared/src/coding-plan-subscription.ts` (Z.ai account feature: types only).
//!
//! The TypeScript file is the request / response vocabulary of the Z.ai / BigModel coding plan
//! purchase service (products, previews, payment channels, Stripe / PayPal flows, enterprise
//! orders). That service has no behaviour and no network code in this port (docs/PORTING.md
//! section 7), and nothing in the port reads or stores those billing shapes, so only the items
//! another file or a stored / wire value needs are kept:
//! - `ForceUpdateConfig` (read by force_update.rs from the client configuration);
//! - `CodingPlanSubscriptionProviderId` (the coding plan provider ids that appear in stored
//!   provider identities);
//! - `CodingPlanUnavailableReason` and `CODING_PLAN_SYSTEM_BUSY` (status values other code
//!   compares against).
//!
//! Not kept (no consumer in the port): the purchase, preview, payment, agreement, Stripe,
//! PayPal and enterprise order request / response interfaces, the static product / team product
//! / billing discount configuration types, the start plan and manual claim plan types, and the
//! `CodingPlanPayType` / `CodingPlanOverseasPaymentChannel` / `EnterpriseCodingPlan*` unions.

use serde::{Deserialize, Serialize};

/// The coding plan subscription providers (`CodingPlanSubscriptionProviderId`, the
/// `BUILTIN_MODEL_PROVIDER_IDS` coding plan members).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CodingPlanSubscriptionProviderId {
    /// `account:zai-individual-coding-plan`.
    #[serde(rename = "account:zai-individual-coding-plan")]
    ZaiIndividualCodingPlan,
    /// `account:zai-team-coding-plan`.
    #[serde(rename = "account:zai-team-coding-plan")]
    ZaiTeamCodingPlan,
    /// `account:zai-start-plan`.
    #[serde(rename = "account:zai-start-plan")]
    ZaiStartPlan,
    /// `account:bigmodel-individual-coding-plan`.
    #[serde(rename = "account:bigmodel-individual-coding-plan")]
    BigmodelIndividualCodingPlan,
    /// `account:bigmodel-team-coding-plan`.
    #[serde(rename = "account:bigmodel-team-coding-plan")]
    BigmodelTeamCodingPlan,
    /// `account:bigmodel-start-plan`.
    #[serde(rename = "account:bigmodel-start-plan")]
    BigmodelStartPlan,
}

/// The error code the coding plan service reports when its system is busy.
pub const CODING_PLAN_SYSTEM_BUSY: &str = "coding_plan_system_busy";

/// Why coding plan information is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodingPlanUnavailableReason {
    /// The user is not signed in.
    NotAuthenticated,
    /// The request failed.
    RequestFailed,
}

/// The forced update configuration of the client configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForceUpdateConfig {
    /// The minimal version a client must run.
    pub minimal_version: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn kept_shapes_use_the_wire_values() {
        assert_eq!(
            serde_json::to_value(CodingPlanSubscriptionProviderId::BigmodelStartPlan).ok(),
            Some(json!("account:bigmodel-start-plan"))
        );
        assert_eq!(
            serde_json::to_value(CodingPlanUnavailableReason::NotAuthenticated).ok(),
            Some(json!("not_authenticated"))
        );
        let config: ForceUpdateConfig =
            serde_json::from_value(json!({"minimalVersion": "4.0.0"})).expect("a config");
        assert_eq!(config.minimal_version, "4.0.0");
        assert_eq!(CODING_PLAN_SYSTEM_BUSY, "coding_plan_system_busy");
    }
}
