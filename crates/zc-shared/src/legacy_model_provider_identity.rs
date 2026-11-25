//! Port of `packages/shared/src/legacy-model-provider-identity.ts`: the one-way upgrade of
//! provider ids and official GLM model ids written by released versions.
//!
//! Calls `official_glm_model_id::normalize_official_glm_model_id` of another lane (coded against
//! the name docs/PORTING.md section 3 predicts).

use std::sync::OnceLock;

use zc_regex::JsRegex;

use super::model_provider_types::{BUILTIN_MODEL_PROVIDER_IDS, BUILTIN_PROVIDER_TEMPLATE_IDS};
use super::official_glm_model_id::normalize_official_glm_model_id;

fn official_provider_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(
            r"^(?:builtin:(?:zai|bigmodel)(?:-start-plan|-coding-plan)?|account:(?:zai|bigmodel)-(?:start-plan|individual-coding-plan|team-coding-plan))$",
            "",
        )
        .expect("the official provider pattern is a valid expression")
    })
}

/// Normalises the GLM model id of an official provider. The site of a user-defined provider is
/// never guessed from its name, and the bound identity of an off-peak ticket must not change.
pub fn migrate_legacy_official_glm_model_id(provider_id: &str, model_id: &str) -> String {
    if official_provider_pattern().is_match(provider_id) {
        normalize_official_glm_model_id(model_id).to_string()
    } else {
        model_id.to_owned()
    }
}

/// Only for the one-way upgrade of released old data; not a runtime provider alias or selection
/// fallback. Interpreting an old coding plan by the current account would lose the original
/// intent in offline or SSH migrations. The individual plan of the same family is only the
/// deterministic landing point of the migration; mapping it to the current account is left to
/// the effective selection resolution, and execution must not bind by it. The migration does not
/// check whether the model or level is available; an ordinary unknown id is no evidence of the
/// old format.
pub fn migrate_legacy_model_provider_id(provider_id: &str) -> Option<String> {
    let migrated = match provider_id {
        "builtin:bigmodel" => BUILTIN_PROVIDER_TEMPLATE_IDS.bigmodel,
        "builtin:zai" => BUILTIN_PROVIDER_TEMPLATE_IDS.zai,
        "builtin:bigmodel-start-plan" => BUILTIN_MODEL_PROVIDER_IDS.bigmodel_start_plan,
        "builtin:zai-start-plan" => BUILTIN_MODEL_PROVIDER_IDS.zai_start_plan,
        "builtin:bigmodel-coding-plan" => {
            BUILTIN_MODEL_PROVIDER_IDS.bigmodel_individual_coding_plan
        }
        "builtin:zai-coding-plan" => BUILTIN_MODEL_PROVIDER_IDS.zai_individual_coding_plan,
        other if other.starts_with("builtin:") => return None,
        other => other,
    };
    Some(migrated.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    // From test/legacyModelProviderIdentity.test.ts.
    #[test]
    fn converts_every_old_identity_statically() {
        for family in ["bigmodel", "zai"] {
            let pairs = [
                (format!("builtin:{family}"), format!("{family}-api")),
                (
                    format!("builtin:{family}-start-plan"),
                    format!("account:{family}-start-plan"),
                ),
                (
                    format!("builtin:{family}-coding-plan"),
                    format!("account:{family}-individual-coding-plan"),
                ),
            ];
            for (old_id, current_id) in pairs {
                assert_eq!(
                    migrate_legacy_model_provider_id(&old_id).as_deref(),
                    Some(current_id.as_str())
                );
                assert_eq!(
                    migrate_legacy_model_provider_id(&current_id).as_deref(),
                    Some(current_id.as_str())
                );
            }
        }
    }

    #[test]
    fn retired_builtins_become_empty_and_unknown_ids_stay() {
        assert_eq!(migrate_legacy_model_provider_id("builtin:zapi"), None);
        assert_eq!(migrate_legacy_model_provider_id("builtin:unknown"), None);
        assert_eq!(
            migrate_legacy_model_provider_id("user-proxy").as_deref(),
            Some("user-proxy")
        );
        assert_eq!(
            migrate_legacy_model_provider_id("account:bigmodel-team-coding-plan").as_deref(),
            Some("account:bigmodel-team-coding-plan")
        );
    }

    // From test/official-glm-model-id.test.ts.
    #[test]
    fn migrates_glm_ids_only_for_official_providers() {
        for provider in [
            "builtin:zai-start-plan",
            "builtin:bigmodel-coding-plan",
            "account:zai-start-plan",
        ] {
            assert_eq!(
                migrate_legacy_official_glm_model_id(provider, "glm-5.3-flash"),
                "GLM-5.3-Flash"
            );
        }
        for provider in [
            "openrouter",
            "my-provider",
            "zai-api",
            "account:zai-off-peak",
        ] {
            assert_eq!(
                migrate_legacy_official_glm_model_id(provider, "glm-5.3-flash"),
                "glm-5.3-flash"
            );
        }
    }
}
