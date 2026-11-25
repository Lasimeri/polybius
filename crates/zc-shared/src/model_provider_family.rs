//! Port of `packages/shared/src/model-provider-family.ts`: the provider families (Z.ai and
//! BigModel) and the visibility rules derived from them.
//!
//! Differences from the TypeScript:
//! - The spec table is static, so [`ModelProviderFamilySpec`] holds `&'static str` and the typed
//!   provider ids, and is only serialized. The two lookup maps of the TypeScript are searches of
//!   the table.
//! - The table is empty, so [`resolve_model_provider_family_id_by_base_url`] can match no host
//!   and returns `None` for every input; the `new URL` hostname parse of the TypeScript has no
//!   observable effect and is not performed.
//! - The `params` objects are options structs named after their functions.

use serde::{Deserialize, Serialize};

use super::model_provider_types::BuiltinModelProviderId;
use super::oauth::{BIGMODEL_PROVIDER_ID, ZAI_PROVIDER_ID};

/// A provider family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelProviderFamilyId {
    /// `"zai"`
    Zai,
    /// `"bigmodel"`
    Bigmodel,
}

/// The domain of a provider family (the same values as [`ModelProviderFamilyId`]).
pub type ProviderFamilyDomain = ModelProviderFamilyId;

/// The description of one provider family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProviderFamilySpec {
    /// The family.
    pub id: ModelProviderFamilyId,
    /// The display label.
    pub label: &'static str,
    /// The root domain of the family's endpoints.
    pub root_domain: &'static str,
    /// The OAuth provider (`"zai"` or `"bigmodel"`).
    pub oauth_provider_id: &'static str,
    /// The start plan provider.
    pub start_plan_provider_id: BuiltinModelProviderId,
    /// The individual coding plan provider.
    pub individual_coding_plan_provider_id: BuiltinModelProviderId,
    /// The team coding plan provider.
    pub team_coding_plan_provider_id: BuiltinModelProviderId,
    /// Where team coding plans are managed.
    pub team_coding_plan_manage_url: &'static str,
}

/// ZCodium removed the Zhipu plan system (zhipu-account, Coding Plan): Z.ai and BigModel are
/// ordinary API key preset providers now. With this table empty every family resolution returns
/// `None` and every `should_show_*` returns `true`; the types and functions stay for the dormant
/// account subsystem code and go away when that subsystem is deleted.
pub const MODEL_PROVIDER_FAMILY_SPECS: &[ModelProviderFamilySpec] = &[];

// The fallback for the empty table: dormant consumers (plan hooks, OAuth effects) still
// destructure fields, so an empty spec gives them a harmless placeholder instead of an undefined
// crash; no account provider can be selected, so these fields never reach a real request.
const EMPTY_MODEL_PROVIDER_FAMILY_SPEC: ModelProviderFamilySpec = ModelProviderFamilySpec {
    id: ModelProviderFamilyId::Zai,
    label: "",
    root_domain: "",
    oauth_provider_id: ZAI_PROVIDER_ID,
    start_plan_provider_id: BuiltinModelProviderId::ZaiStartPlan,
    individual_coding_plan_provider_id: BuiltinModelProviderId::ZaiIndividualCodingPlan,
    team_coding_plan_provider_id: BuiltinModelProviderId::ZaiTeamCodingPlan,
    team_coding_plan_manage_url: "",
};

/// The spec of a family (the empty placeholder when the table has none).
pub fn get_model_provider_family_spec(family_id: ModelProviderFamilyId) -> ModelProviderFamilySpec {
    MODEL_PROVIDER_FAMILY_SPECS
        .iter()
        .find(|spec| spec.id == family_id)
        .copied()
        .unwrap_or(EMPTY_MODEL_PROVIDER_FAMILY_SPEC)
}

/// The family of a built-in account provider id.
pub fn resolve_model_provider_family_id_by_provider_id(
    provider_id: &str,
) -> Option<ModelProviderFamilyId> {
    let provider_id = BuiltinModelProviderId::from_id(provider_id)?;
    MODEL_PROVIDER_FAMILY_SPECS
        .iter()
        .find(|spec| {
            [
                spec.start_plan_provider_id,
                spec.individual_coding_plan_provider_id,
                spec.team_coding_plan_provider_id,
            ]
            .contains(&provider_id)
        })
        .map(|spec| spec.id)
}

/// The family whose root domain hosts `base_url` (see the module notes: always `None` while the
/// table is empty).
pub fn resolve_model_provider_family_id_by_base_url(
    base_url: Option<&str>,
) -> Option<ModelProviderFamilyId> {
    let trimmed = base_url?.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() || MODEL_PROVIDER_FAMILY_SPECS.is_empty() {
        return None;
    }
    None
}

/// The spec of the family of a provider id.
pub fn resolve_model_provider_family_spec_by_provider_id(
    provider_id: &str,
) -> Option<ModelProviderFamilySpec> {
    resolve_model_provider_family_id_by_provider_id(provider_id).map(get_model_provider_family_spec)
}

/// The label of the family of a provider id.
pub fn resolve_model_provider_family_label_by_provider_id(
    provider_id: &str,
) -> Option<&'static str> {
    resolve_model_provider_family_spec_by_provider_id(provider_id).map(|spec| spec.label)
}

/// `"zai"` or `"bigmodel"` as a domain, anything else `None`.
pub fn normalize_provider_family_domain(value: Option<&str>) -> Option<ProviderFamilyDomain> {
    match value? {
        "zai" => Some(ModelProviderFamilyId::Zai),
        "bigmodel" => Some(ModelProviderFamilyId::Bigmodel),
        _ => None,
    }
}

/// The domain of an OAuth provider.
pub fn resolve_provider_family_domain_from_oauth_provider(
    provider: Option<&str>,
) -> Option<ProviderFamilyDomain> {
    match provider? {
        provider if provider == ZAI_PROVIDER_ID => Some(ModelProviderFamilyId::Zai),
        provider if provider == BIGMODEL_PROVIDER_ID => Some(ModelProviderFamilyId::Bigmodel),
        _ => None,
    }
}

/// The input of [`should_show_model_provider_family_for_domain`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShouldShowModelProviderFamilyForDomainOptions {
    /// The family.
    pub family_id: ModelProviderFamilyId,
    /// The domain in effect.
    pub provider_family_domain: Option<ProviderFamilyDomain>,
}

/// A family shows when no domain is in effect or the domain is the family's.
pub fn should_show_model_provider_family_for_domain(
    params: ShouldShowModelProviderFamilyForDomainOptions,
) -> bool {
    match params.provider_family_domain {
        None => true,
        Some(domain) => params.family_id == domain,
    }
}

/// The input of [`should_show_model_provider_family_for_active_oauth`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShouldShowModelProviderFamilyForActiveOAuthOptions<'a> {
    /// The family.
    pub family_id: ModelProviderFamilyId,
    /// The active OAuth provider.
    pub active_oauth_provider: Option<&'a str>,
}

/// [`should_show_model_provider_family_for_domain`] with the domain of the active OAuth
/// provider.
pub fn should_show_model_provider_family_for_active_oauth(
    params: ShouldShowModelProviderFamilyForActiveOAuthOptions<'_>,
) -> bool {
    should_show_model_provider_family_for_domain(ShouldShowModelProviderFamilyForDomainOptions {
        family_id: params.family_id,
        provider_family_domain: resolve_provider_family_domain_from_oauth_provider(
            params.active_oauth_provider,
        ),
    })
}

/// The input of [`should_show_builtin_model_provider_for_domain`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShouldShowBuiltinModelProviderForDomainOptions<'a> {
    /// The provider id.
    pub provider_id: &'a str,
    /// The domain in effect.
    pub provider_family_domain: Option<ProviderFamilyDomain>,
}

/// A provider outside every family always shows; a family provider follows its family.
pub fn should_show_builtin_model_provider_for_domain(
    params: ShouldShowBuiltinModelProviderForDomainOptions<'_>,
) -> bool {
    let Some(family_id) = resolve_model_provider_family_id_by_provider_id(params.provider_id)
    else {
        return true;
    };
    should_show_model_provider_family_for_domain(ShouldShowModelProviderFamilyForDomainOptions {
        family_id,
        provider_family_domain: params.provider_family_domain,
    })
}

/// The input of [`should_show_builtin_model_provider_for_active_oauth`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShouldShowBuiltinModelProviderForActiveOAuthOptions<'a> {
    /// The provider id.
    pub provider_id: &'a str,
    /// The active OAuth provider.
    pub active_oauth_provider: Option<&'a str>,
}

/// [`should_show_builtin_model_provider_for_domain`] with the domain of the active OAuth
/// provider.
pub fn should_show_builtin_model_provider_for_active_oauth(
    params: ShouldShowBuiltinModelProviderForActiveOAuthOptions<'_>,
) -> bool {
    should_show_builtin_model_provider_for_domain(ShouldShowBuiltinModelProviderForDomainOptions {
        provider_id: params.provider_id,
        provider_family_domain: resolve_provider_family_domain_from_oauth_provider(
            params.active_oauth_provider,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_table_resolves_nothing_and_shows_everything() {
        assert_eq!(
            resolve_model_provider_family_id_by_provider_id("account:zai-start-plan"),
            None
        );
        assert_eq!(
            resolve_model_provider_family_id_by_base_url(Some("https://api.z.ai/v1")),
            None
        );
        assert_eq!(
            resolve_model_provider_family_label_by_provider_id("account:zai-start-plan"),
            None
        );
        assert_eq!(
            get_model_provider_family_spec(ModelProviderFamilyId::Bigmodel),
            EMPTY_MODEL_PROVIDER_FAMILY_SPEC
        );
        assert!(should_show_builtin_model_provider_for_active_oauth(
            ShouldShowBuiltinModelProviderForActiveOAuthOptions {
                provider_id: "account:bigmodel-start-plan",
                active_oauth_provider: Some("zai"),
            }
        ));
    }

    #[test]
    fn domains_follow_the_oauth_provider() {
        assert_eq!(
            normalize_provider_family_domain(Some("bigmodel")),
            Some(ModelProviderFamilyId::Bigmodel)
        );
        assert_eq!(normalize_provider_family_domain(Some("other")), None);
        assert!(!should_show_model_provider_family_for_active_oauth(
            ShouldShowModelProviderFamilyForActiveOAuthOptions {
                family_id: ModelProviderFamilyId::Zai,
                active_oauth_provider: Some("bigmodel"),
            }
        ));
        assert!(should_show_model_provider_family_for_active_oauth(
            ShouldShowModelProviderFamilyForActiveOAuthOptions {
                family_id: ModelProviderFamilyId::Zai,
                active_oauth_provider: Some("github"),
            }
        ));
    }
}
