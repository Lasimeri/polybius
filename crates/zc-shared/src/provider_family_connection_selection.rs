//! Port of `packages/shared/src/provider-family-connection-selection.ts`: which plan a provider
//! family connects through.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, discriminated_union, literal, object, string};

fn non_empty_string() -> Schema {
    string().trim().min(1)
}

/// The connection selection of one provider family.
pub fn provider_family_connection_selection_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([("kind", literal("start-plan"))]).strict(),
            object([("kind", literal("individual-coding-plan"))]).strict(),
            object([
                ("kind", literal("team-coding-plan")),
                ("productId", non_empty_string()),
                ("organizationId", non_empty_string()),
                ("projectId", non_empty_string()),
            ])
            .strict(),
        ],
    )
}

/// The connection selections of the two provider families.
pub fn provider_family_connection_selection_settings_schema() -> Schema {
    object([
        (
            "zai",
            provider_family_connection_selection_schema().optional(),
        ),
        (
            "bigmodel",
            provider_family_connection_selection_schema().optional(),
        ),
    ])
    .partial()
}

/// The user's intent of how to connect one provider family; holds no account identity and no
/// dynamic credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum ProviderFamilyConnectionSelection {
    /// `"start-plan"`
    #[serde(rename = "start-plan")]
    StartPlan,
    /// `"individual-coding-plan"`
    #[serde(rename = "individual-coding-plan")]
    IndividualCodingPlan,
    /// `"team-coding-plan"`: a plan of a team project.
    #[serde(rename = "team-coding-plan")]
    TeamCodingPlan {
        /// The plan product.
        product_id: String,
        /// The organization.
        organization_id: String,
        /// The project.
        project_id: String,
    },
}

/// The type inferred from [`provider_family_connection_selection_settings_schema`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderFamilyConnectionSelectionSettings {
    /// The selection for the Z.ai family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zai: Option<ProviderFamilyConnectionSelection>,
    /// The selection for the BigModel family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bigmodel: Option<ProviderFamilyConnectionSelection>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn settings_round_trip() {
        let value = json!({
            "zai": {"kind": "start-plan"},
            "bigmodel": {
                "kind": "team-coding-plan",
                "productId": "p",
                "organizationId": "o",
                "projectId": "j"
            }
        });
        let parsed = provider_family_connection_selection_settings_schema()
            .parse(&value)
            .expect("valid");
        let typed: ProviderFamilyConnectionSelectionSettings =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(
            typed.zai,
            Some(ProviderFamilyConnectionSelection::StartPlan)
        );
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
    }

    #[test]
    fn rejects_blank_ids_and_extra_keys() {
        let schema = provider_family_connection_selection_schema();
        let rejected = [
            json!({"kind": "team-coding-plan", "productId": " ", "organizationId": "o", "projectId": "j"}),
            json!({"kind": "start-plan", "productId": "p"}),
            json!({"kind": "unknown"}),
        ];
        for value in rejected {
            assert!(!schema.safe_parse(&value).success, "{value}");
        }
        assert_eq!(
            schema
                .parse(&json!({
                    "kind": "team-coding-plan", "productId": " p ", "organizationId": "o",
                    "projectId": "j"
                }))
                .expect("valid")["productId"],
            json!("p")
        );
    }
}
