//! Port of `packages/shared/src/model-provider-types.ts`: the built-in model provider ids and the
//! connectivity result of a model.
//!
//! The TypeScript `as const` objects are structs of `&'static str` fields held in constants;
//! their key unions and value unions are the enums [`BuiltinOAuthProviderId`] and
//! [`BuiltinModelProviderId`]. [`ModelConnectivityResult`] is an enum that crosses JSON as
//! `{ "success": true }` or `{ "success": false, "error": {...} }`.

use serde::{Deserialize, Serialize};

/// The template ids of the built-in API providers (`BUILTIN_PROVIDER_TEMPLATE_IDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinProviderTemplateIds {
    /// `"zai-api"`
    pub zai: &'static str,
    /// `"bigmodel-api"`
    pub bigmodel: &'static str,
}

/// The template ids of the built-in API providers.
pub const BUILTIN_PROVIDER_TEMPLATE_IDS: BuiltinProviderTemplateIds = BuiltinProviderTemplateIds {
    zai: "zai-api",
    bigmodel: "bigmodel-api",
};

/// The provider ids of the built-in account providers (`BUILTIN_MODEL_PROVIDER_IDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinModelProviderIds {
    /// `"account:zai-individual-coding-plan"`
    pub zai_individual_coding_plan: &'static str,
    /// `"account:zai-team-coding-plan"`
    pub zai_team_coding_plan: &'static str,
    /// `"account:zai-start-plan"`
    pub zai_start_plan: &'static str,
    /// `"account:bigmodel-individual-coding-plan"`
    pub bigmodel_individual_coding_plan: &'static str,
    /// `"account:bigmodel-team-coding-plan"`
    pub bigmodel_team_coding_plan: &'static str,
    /// `"account:bigmodel-start-plan"`
    pub bigmodel_start_plan: &'static str,
}

/// The provider ids of the built-in account providers.
pub const BUILTIN_MODEL_PROVIDER_IDS: BuiltinModelProviderIds = BuiltinModelProviderIds {
    zai_individual_coding_plan: "account:zai-individual-coding-plan",
    zai_team_coding_plan: "account:zai-team-coding-plan",
    zai_start_plan: "account:zai-start-plan",
    bigmodel_individual_coding_plan: "account:bigmodel-individual-coding-plan",
    bigmodel_team_coding_plan: "account:bigmodel-team-coding-plan",
    bigmodel_start_plan: "account:bigmodel-start-plan",
};

/// A key of [`BUILTIN_MODEL_PROVIDER_IDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuiltinOAuthProviderId {
    /// `"zaiIndividualCodingPlan"`
    ZaiIndividualCodingPlan,
    /// `"zaiTeamCodingPlan"`
    ZaiTeamCodingPlan,
    /// `"zaiStartPlan"`
    ZaiStartPlan,
    /// `"bigmodelIndividualCodingPlan"`
    BigmodelIndividualCodingPlan,
    /// `"bigmodelTeamCodingPlan"`
    BigmodelTeamCodingPlan,
    /// `"bigmodelStartPlan"`
    BigmodelStartPlan,
}

impl BuiltinOAuthProviderId {
    /// The provider id this key maps to.
    pub fn provider_id(self) -> BuiltinModelProviderId {
        match self {
            BuiltinOAuthProviderId::ZaiIndividualCodingPlan => {
                BuiltinModelProviderId::ZaiIndividualCodingPlan
            }
            BuiltinOAuthProviderId::ZaiTeamCodingPlan => BuiltinModelProviderId::ZaiTeamCodingPlan,
            BuiltinOAuthProviderId::ZaiStartPlan => BuiltinModelProviderId::ZaiStartPlan,
            BuiltinOAuthProviderId::BigmodelIndividualCodingPlan => {
                BuiltinModelProviderId::BigmodelIndividualCodingPlan
            }
            BuiltinOAuthProviderId::BigmodelTeamCodingPlan => {
                BuiltinModelProviderId::BigmodelTeamCodingPlan
            }
            BuiltinOAuthProviderId::BigmodelStartPlan => BuiltinModelProviderId::BigmodelStartPlan,
        }
    }
}

/// A value of [`BUILTIN_MODEL_PROVIDER_IDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuiltinModelProviderId {
    /// `"account:zai-individual-coding-plan"`
    #[serde(rename = "account:zai-individual-coding-plan")]
    ZaiIndividualCodingPlan,
    /// `"account:zai-team-coding-plan"`
    #[serde(rename = "account:zai-team-coding-plan")]
    ZaiTeamCodingPlan,
    /// `"account:zai-start-plan"`
    #[serde(rename = "account:zai-start-plan")]
    ZaiStartPlan,
    /// `"account:bigmodel-individual-coding-plan"`
    #[serde(rename = "account:bigmodel-individual-coding-plan")]
    BigmodelIndividualCodingPlan,
    /// `"account:bigmodel-team-coding-plan"`
    #[serde(rename = "account:bigmodel-team-coding-plan")]
    BigmodelTeamCodingPlan,
    /// `"account:bigmodel-start-plan"`
    #[serde(rename = "account:bigmodel-start-plan")]
    BigmodelStartPlan,
}

impl BuiltinModelProviderId {
    /// Every built-in provider id, in declaration order.
    pub const ALL: [BuiltinModelProviderId; 6] = [
        BuiltinModelProviderId::ZaiIndividualCodingPlan,
        BuiltinModelProviderId::ZaiTeamCodingPlan,
        BuiltinModelProviderId::ZaiStartPlan,
        BuiltinModelProviderId::BigmodelIndividualCodingPlan,
        BuiltinModelProviderId::BigmodelTeamCodingPlan,
        BuiltinModelProviderId::BigmodelStartPlan,
    ];

    /// The id text.
    pub fn as_str(self) -> &'static str {
        match self {
            BuiltinModelProviderId::ZaiIndividualCodingPlan => {
                BUILTIN_MODEL_PROVIDER_IDS.zai_individual_coding_plan
            }
            BuiltinModelProviderId::ZaiTeamCodingPlan => {
                BUILTIN_MODEL_PROVIDER_IDS.zai_team_coding_plan
            }
            BuiltinModelProviderId::ZaiStartPlan => BUILTIN_MODEL_PROVIDER_IDS.zai_start_plan,
            BuiltinModelProviderId::BigmodelIndividualCodingPlan => {
                BUILTIN_MODEL_PROVIDER_IDS.bigmodel_individual_coding_plan
            }
            BuiltinModelProviderId::BigmodelTeamCodingPlan => {
                BUILTIN_MODEL_PROVIDER_IDS.bigmodel_team_coding_plan
            }
            BuiltinModelProviderId::BigmodelStartPlan => {
                BUILTIN_MODEL_PROVIDER_IDS.bigmodel_start_plan
            }
        }
    }

    /// The built-in provider with this id, or `None`.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.as_str() == id)
    }
}

/// Whether `id` is one of the built-in account provider ids.
pub fn is_builtin_model_provider_id(id: &str) -> bool {
    BuiltinModelProviderId::from_id(id).is_some()
}

/// Whether `id` is a Z.ai coding plan provider (individual, team or start plan).
pub fn is_zai_coding_plan_provider_id(id: &str) -> bool {
    id == BUILTIN_MODEL_PROVIDER_IDS.zai_individual_coding_plan
        || id == BUILTIN_MODEL_PROVIDER_IDS.zai_team_coding_plan
        || id == BUILTIN_MODEL_PROVIDER_IDS.zai_start_plan
}

/// Whether `id` is the BigModel start plan provider.
pub fn is_big_model_start_plan_provider_id(id: &str) -> bool {
    id == BUILTIN_MODEL_PROVIDER_IDS.bigmodel_start_plan
}

/// Whether `id` is a start plan provider of either family.
pub fn is_start_plan_model_provider_id(id: &str) -> bool {
    id == BUILTIN_MODEL_PROVIDER_IDS.zai_start_plan
        || id == BUILTIN_MODEL_PROVIDER_IDS.bigmodel_start_plan
}

/// The individual coding plan (neither start plan nor team plan).
/// The start plan shows the claim or payment card through `disconnected`, the team plan has text
/// of its own, and only the individual plan needs "the server says there is no entitlement" told
/// apart as "not subscribed".
pub fn is_individual_coding_plan_model_provider_id(id: &str) -> bool {
    id == BUILTIN_MODEL_PROVIDER_IDS.zai_individual_coding_plan
        || id == BUILTIN_MODEL_PROVIDER_IDS.bigmodel_individual_coding_plan
}

/// Whether `id` is any coding plan provider of either family.
pub fn is_coding_plan_model_provider_id(id: &str) -> bool {
    is_zai_coding_plan_provider_id(id)
        || id == BUILTIN_MODEL_PROVIDER_IDS.bigmodel_individual_coding_plan
        || id == BUILTIN_MODEL_PROVIDER_IDS.bigmodel_team_coding_plan
        || id == BUILTIN_MODEL_PROVIDER_IDS.bigmodel_start_plan
}

/// The eligibility failures the settings connection test has confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelConnectivityErrorCode {
    /// `"provider-unavailable"`
    ProviderUnavailable,
    /// `"model-unavailable"`
    ModelUnavailable,
}

/// The error of a failed connectivity test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConnectivityError {
    /// The message.
    pub message: String,
    /// An eligibility failure the settings connection test confirmed; other execution errors keep
    /// their original message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<ModelConnectivityErrorCode>,
}

/// The connectivity test result of one model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ModelConnectivityResultWire",
    into = "ModelConnectivityResultWire"
)]
pub enum ModelConnectivityResult {
    /// `{ success: true }`
    Success,
    /// `{ success: false, error }`
    Failure {
        /// What went wrong.
        error: ModelConnectivityError,
    },
}

#[derive(Serialize, Deserialize)]
struct ModelConnectivityResultWire {
    success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<ModelConnectivityError>,
}

impl TryFrom<ModelConnectivityResultWire> for ModelConnectivityResult {
    type Error = String;

    fn try_from(wire: ModelConnectivityResultWire) -> Result<Self, Self::Error> {
        match (wire.success, wire.error) {
            (true, _) => Ok(ModelConnectivityResult::Success),
            (false, Some(error)) => Ok(ModelConnectivityResult::Failure { error }),
            (false, None) => Err("a failed connectivity result needs an error".to_owned()),
        }
    }
}

impl From<ModelConnectivityResult> for ModelConnectivityResultWire {
    fn from(result: ModelConnectivityResult) -> Self {
        match result {
            ModelConnectivityResult::Success => ModelConnectivityResultWire {
                success: true,
                error: None,
            },
            ModelConnectivityResult::Failure { error } => ModelConnectivityResultWire {
                success: false,
                error: Some(error),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn classifies_provider_ids() {
        let rows = [
            // id, builtin, zai coding, individual, start, coding
            (
                "account:zai-individual-coding-plan",
                true,
                true,
                true,
                false,
                true,
            ),
            (
                "account:zai-team-coding-plan",
                true,
                true,
                false,
                false,
                true,
            ),
            ("account:zai-start-plan", true, true, false, true, true),
            (
                "account:bigmodel-individual-coding-plan",
                true,
                false,
                true,
                false,
                true,
            ),
            (
                "account:bigmodel-team-coding-plan",
                true,
                false,
                false,
                false,
                true,
            ),
            (
                "account:bigmodel-start-plan",
                true,
                false,
                false,
                true,
                true,
            ),
            ("zai-api", false, false, false, false, false),
        ];
        for (id, builtin, zai, individual, start, coding) in rows {
            assert_eq!(is_builtin_model_provider_id(id), builtin, "{id}");
            assert_eq!(is_zai_coding_plan_provider_id(id), zai, "{id}");
            assert_eq!(
                is_individual_coding_plan_model_provider_id(id),
                individual,
                "{id}"
            );
            assert_eq!(is_start_plan_model_provider_id(id), start, "{id}");
            assert_eq!(is_coding_plan_model_provider_id(id), coding, "{id}");
        }
        assert!(is_big_model_start_plan_provider_id(
            "account:bigmodel-start-plan"
        ));
        assert!(!is_big_model_start_plan_provider_id(
            "account:zai-start-plan"
        ));
    }

    #[test]
    fn keys_map_to_ids_and_ids_serialize_as_text() {
        assert_eq!(
            BuiltinOAuthProviderId::BigmodelTeamCodingPlan.provider_id(),
            BuiltinModelProviderId::BigmodelTeamCodingPlan
        );
        for id in BuiltinModelProviderId::ALL {
            assert_eq!(
                serde_json::to_value(id).expect("serializes"),
                json!(id.as_str())
            );
        }
        assert_eq!(
            serde_json::to_value(BuiltinOAuthProviderId::ZaiStartPlan).expect("serializes"),
            json!("zaiStartPlan")
        );
    }

    #[test]
    fn connectivity_results_round_trip() {
        let cases = [
            json!({"success": true}),
            json!({"success": false, "error": {"message": "nope"}}),
            json!({"success": false, "error": {"message": "x", "code": "model-unavailable"}}),
        ];
        for value in cases {
            let typed: ModelConnectivityResult =
                serde_json::from_value(value.clone()).expect("deserializes");
            assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        }
        assert!(
            serde_json::from_value::<ModelConnectivityResult>(json!({"success": false})).is_err()
        );
    }
}
