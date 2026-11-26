//! Port of `packages/provider-node/src/retired-zhipu-provider-migration.ts`: the one-time
//! reconciliation of personal entries that point at retired Zhipu account providers.
//!
//! Differences from the TypeScript: "unchanged" is decided by flags instead of object identity
//! (`providers === current.providers`); the result is `None` when nothing changes. The
//! migration is data cleanup only; no account behaviour is ported.

use zc_provider::config::model_config::ModelConfigRules;
use zc_provider::config::provider_config::{ProviderConfigMap, ProviderTemplateMap};
use zc_provider::config_service::{ProviderConfigLayerSnapshot, ProviderConfigLayerUpdate};
use zc_provider::registry::ModelSelection;

/// The provider entities retired by the de-Zhipu change: the 8 `account:*` provider rules
/// (access `zhipu-account`) that revision 30 to 31 of `config/provider/zcode-builtin.json`
/// removed.
///
/// They must be listed explicitly instead of "not in builtin means retired": the personal layer
/// holds the user's data and history, and providers the user created are never in builtin, so
/// a dynamic test would delete them too.
pub const RETIRED_ZHIPU_PROVIDER_IDS: [&str; 8] = [
    "account:bigmodel-individual-coding-plan",
    "account:bigmodel-offpeak-idle-plan",
    "account:bigmodel-start-plan",
    "account:bigmodel-team-coding-plan",
    "account:zai-individual-coding-plan",
    "account:zai-offpeak-idle-plan",
    "account:zai-start-plan",
    "account:zai-team-coding-plan",
];

/// The retired templates (empty today).
///
/// They used to be `zai-api` / `bigmodel-api` (plan templates); since the "Coding Plan API Key
/// presets" came back they are no retired entities any more: the account system is still
/// removed and these two are ordinary api-key presets (see the revision section of
/// docs/specs/flatten-provider-zones.md). The export and the filter stay, so a later retired
/// template is cleaned up here as well.
pub const RETIRED_ZHIPU_PROVIDER_TEMPLATE_IDS: [&str; 0] = [];

/// The fallback of a selected model of a retired account provider, by id prefix.
///
/// A prefix mapping rather than an "old id to new id" table: plan names (start-plan,
/// coding-plan, offpeak, ...) are product iterations that come and go, while the prefixes
/// `account:zai-` and `account:bigmodel-` are the only stable family signal in builtin, and the
/// fallback only needs the family. The target is the api-key standard preset kept in the same
/// family, not an arbitrary provider: the model habits the user built on Zhipu only hold there.
struct RetiredProviderFallback {
    prefix: &'static str,
    template_id: &'static str,
}

const RETIRED_PROVIDER_FALLBACKS: [RetiredProviderFallback; 2] = [
    RetiredProviderFallback {
        prefix: "account:zai-",
        template_id: "zai-standard-api",
    },
    RetiredProviderFallback {
        prefix: "account:bigmodel-",
        template_id: "bigmodel-standard-api",
    },
];

fn is_retired_provider(provider_id: &str) -> bool {
    RETIRED_ZHIPU_PROVIDER_IDS.contains(&provider_id)
}

/// Reconciles, in one go, the personal entries that point at retired Zhipu entities.
///
/// Idempotence comes from the data, not from an extra guard field: the input is "does the
/// current snapshot still hold a retired id", and after the first run all of them are gone, so
/// a second run returns `None`. The caller then skips the write, and an idle run produces no new
/// file version or change notification.
///
/// `None` means nothing to change; a returned update must go to disk as a whole through
/// `personal_repository.update()`, never by editing the file directly.
pub fn create_retired_zhipu_provider_migration_update(
    current: &ProviderConfigLayerSnapshot,
    zcode_builtin: &ProviderConfigLayerSnapshot,
) -> Option<ProviderConfigLayerUpdate> {
    let (providers, providers_changed) = drop_retired_providers(&current.providers);
    let (models, models_changed) = drop_retired_model_rules(&current.models);
    let (provider_order, order_changed) =
        drop_retired_from_order(current.provider_order.as_deref());
    // The personal file stores no templates today (the codec's encode only writes providerOrder,
    // providerConfigRules, modelConfigRules and defaultModelSelection); the same list filters
    // them anyway, so the memory snapshot and a future storage path share one rule.
    let (provider_templates, templates_changed) =
        drop_retired_templates(current.provider_templates.as_ref());
    let (default_model_selection, selection_changed) = resolve_migrated_default_model_selection(
        current.default_model_selection.as_ref(),
        current,
        zcode_builtin,
    );
    if !(providers_changed
        || models_changed
        || order_changed
        || templates_changed
        || selection_changed)
    {
        return None;
    }
    Some(ProviderConfigLayerUpdate {
        providers,
        provider_templates,
        models,
        provider_order: if order_changed {
            provider_order
        } else {
            current.provider_order.clone()
        },
        default_model_selection,
    })
}

fn drop_retired_providers(providers: &ProviderConfigMap) -> (ProviderConfigMap, bool) {
    let mut next = providers.clone();
    let mut changed = false;
    for provider_id in RETIRED_ZHIPU_PROVIDER_IDS {
        if !next.has(provider_id) {
            continue;
        }
        next = next.delete(provider_id);
        changed = true;
    }
    (next, changed)
}

fn drop_retired_model_rules(models: &ModelConfigRules) -> (ModelConfigRules, bool) {
    let mut next = models.clone();
    let mut changed = false;
    for provider_id in RETIRED_ZHIPU_PROVIDER_IDS {
        if !has_exact_model_rule_for_provider(models, provider_id) {
            continue;
        }
        next = next.delete_exact_for_provider(provider_id);
        changed = true;
    }
    (next, changed)
}

fn has_exact_model_rule_for_provider(models: &ModelConfigRules, provider_id: &str) -> bool {
    models.rules().iter().any(|rule| {
        rule.as_exact()
            .is_some_and(|exact| exact.provider_id == provider_id)
    })
}

fn drop_retired_from_order(provider_order: Option<&[String]>) -> (Option<Vec<String>>, bool) {
    let Some(provider_order) = provider_order else {
        return (None, false);
    };
    let next: Vec<String> = provider_order
        .iter()
        .filter(|provider_id| !is_retired_provider(provider_id))
        .cloned()
        .collect();
    let changed = next.len() != provider_order.len();
    (Some(next), changed)
}

fn drop_retired_templates(
    provider_templates: Option<&ProviderTemplateMap>,
) -> (Option<ProviderTemplateMap>, bool) {
    let Some(provider_templates) = provider_templates else {
        return (None, false);
    };
    let kept: Vec<_> = provider_templates
        .entries()
        .into_iter()
        .filter(|(template_id, _)| {
            !RETIRED_ZHIPU_PROVIDER_TEMPLATE_IDS.contains(&template_id.as_str())
        })
        .collect();
    if kept.len() == provider_templates.keys().len() {
        return (Some(provider_templates.clone()), false);
    }
    let next = ProviderTemplateMap::new(kept).expect("the ids of a template map are unique");
    (Some(next), true)
}

fn resolve_migrated_default_model_selection(
    selection: Option<&ModelSelection>,
    current: &ProviderConfigLayerSnapshot,
    zcode_builtin: &ProviderConfigLayerSnapshot,
) -> (Option<ModelSelection>, bool) {
    let Some(selection) = selection.filter(|selection| is_retired_provider(&selection.provider_id))
    else {
        return (selection.cloned(), false);
    };
    // Without a replacement provider the selection is cleared: a dangling providerId is as
    // unusable as before the migration and would keep blocking a new choice. The old options
    // are not inherited: the reasoning level belongs to the account plan's model list, and
    // putting it on a model of the same name of another provider would forge a fact.
    let fallback =
        resolve_retired_provider_fallback(&selection.provider_id, current, zcode_builtin);
    (
        fallback.map(|(provider_id, model_id)| ModelSelection {
            provider_id,
            model_id,
            options: None,
        }),
        true,
    )
}

/// The fallback must first prove that it really exists, or the migration only swaps one
/// dangling reference for another.
///
/// `zai-standard-api` / `bigmodel-standard-api` are builtin templates, not providers; a
/// provider only lands in the personal layer after the user creates it from one in the UI, with
/// the normalized template name as its id seed (see `next_personal_provider_id` of
/// zc-provider). So existence is only checked in the personal layer: after the de-Zhipu change
/// the builtin providers are empty, and falling back to builtin walks into an empty set.
fn resolve_retired_provider_fallback(
    retired_provider_id: &str,
    current: &ProviderConfigLayerSnapshot,
    zcode_builtin: &ProviderConfigLayerSnapshot,
) -> Option<(String, String)> {
    let template_id = RETIRED_PROVIDER_FALLBACKS
        .iter()
        .find(|candidate| retired_provider_id.starts_with(candidate.prefix))?
        .template_id;
    if !current.providers.has(template_id) {
        return None;
    }
    let first_builtin = |ids: Option<&Vec<String>>| ids.and_then(|ids| ids.first().cloned());
    let model_id = first_builtin(
        current
            .providers
            .get(template_id)
            .and_then(|provider| provider.builtin_model_ids.value_ref()),
    )
    .or_else(|| {
        first_builtin(
            zcode_builtin
                .provider_templates
                .as_ref()
                .and_then(|templates| templates.get(template_id))
                .and_then(|template| template.config.builtin_model_ids.value_ref()),
        )
    })
    .filter(|model_id| !model_id.is_empty())?;
    Some((template_id.to_string(), model_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_provider::config::provider_config::ProviderConfig;

    fn snapshot(
        providers: ProviderConfigMap,
        selection: Option<ModelSelection>,
    ) -> ProviderConfigLayerSnapshot {
        ProviderConfigLayerSnapshot {
            revision: "r".to_string(),
            providers,
            provider_templates: None,
            models: ModelConfigRules::empty(),
            provider_order: Some(vec![
                "account:zai-start-plan".to_string(),
                "zai-standard-api".to_string(),
            ]),
            default_model_selection: selection,
        }
    }

    #[test]
    fn retired_entries_are_dropped_and_the_selection_moves_to_the_family_preset() {
        let providers = ProviderConfigMap::from_entries([
            (
                "account:zai-start-plan".to_string(),
                ProviderConfig::empty(),
            ),
            (
                "zai-standard-api".to_string(),
                ProviderConfig::empty()
                    .with_builtin_model_ids(&["glm-5".to_string()])
                    .expect("valid ids"),
            ),
        ])
        .expect("unique ids");
        let current = snapshot(
            providers,
            Some(ModelSelection {
                provider_id: "account:zai-start-plan".to_string(),
                model_id: "glm-4".to_string(),
                options: None,
            }),
        );
        let empty = snapshot(ProviderConfigMap::empty(), None);
        let update = create_retired_zhipu_provider_migration_update(&current, &empty)
            .expect("the retired entries change the layer");
        assert_eq!(update.providers.keys(), ["zai-standard-api"]);
        assert_eq!(
            update.provider_order,
            Some(vec!["zai-standard-api".to_string()])
        );
        assert_eq!(
            update
                .default_model_selection
                .map(|selection| (selection.provider_id, selection.model_id)),
            Some(("zai-standard-api".to_string(), "glm-5".to_string()))
        );
        let migrated = ProviderConfigLayerSnapshot {
            providers: update.providers,
            provider_order: update.provider_order,
            default_model_selection: None,
            ..current
        };
        assert!(create_retired_zhipu_provider_migration_update(&migrated, &empty).is_none());
    }
}
