//! Port of `packages/provider/src/config-service.ts`: the atomic configuration lifecycle of
//! personal providers and models over the Built-in source and the personal repository.
//!
//! Differences from the TypeScript:
//! - Every method blocks and takes a cancel token; thrown `Error`s are
//!   [`ProviderConfigError::Failed`] with the same messages.
//! - The repository's `update(transform)` takes a `FnMut` transform that may fail; the service's
//!   transforms return `Result`.
//! - `read` reads the Built-in source and the personal repository one after the other (the
//!   TypeScript `Promise.all` waits for both as well).
//! - `toLocaleLowerCase` is `str::to_lowercase` (the locale-independent Unicode mapping).
//! - `savePersonalModelDraft`'s six leading positional parameters are [`PersonalModelDraft`].

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;

use crate::config::model_config::{ModelConfig, ModelConfigRules};
use crate::config::provider_config::{
    ApiKeyAccessConfig, ProviderAccessConfig, ProviderConfig, ProviderConfigMap,
    ProviderConfigRule, ProviderGroup, ProviderTemplateLocale, ProviderTemplateMap, json_of,
    resolve_provider_template_name,
};
use crate::config::schema_validation::ProviderConfigError;
use crate::config_overlay::ConfigOverlay;
use crate::owned_order::resolve_owned_order;
use crate::registry::ModelSelection;
use crate::sources::{
    ChangeListener, Listeners, ProviderConfigSnapshot, ProviderSource, Subscription,
};

/// One configuration layer (Built-in or personal).
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfigLayerSnapshot {
    /// The revision of the layer.
    pub revision: String,
    /// The providers.
    pub providers: ProviderConfigMap,
    /// The templates (Built-in only).
    pub provider_templates: Option<ProviderTemplateMap>,
    /// The model rules.
    pub models: ModelConfigRules,
    /// The provider order.
    pub provider_order: Option<Vec<String>>,
    /// The default model selection.
    pub default_model_selection: Option<ModelSelection>,
}

/// A new content of a layer (without revision).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderConfigLayerUpdate {
    /// The providers.
    pub providers: ProviderConfigMap,
    /// The templates.
    pub provider_templates: Option<ProviderTemplateMap>,
    /// The model rules.
    pub models: ModelConfigRules,
    /// The provider order.
    pub provider_order: Option<Vec<String>>,
    /// The default model selection.
    pub default_model_selection: Option<ModelSelection>,
}

/// The transform of a repository update.
pub type LayerTransform<'a> =
    &'a mut dyn FnMut(
        &ProviderConfigLayerSnapshot,
    ) -> Result<ProviderConfigLayerUpdate, ProviderConfigError>;

/// The personal layer: a source that can also be updated atomically.
pub trait PersonalProviderConfigRepository:
    ProviderSource<Arc<ProviderConfigLayerSnapshot>>
{
    /// Replaces the layer with `transform(current)` and returns the stored snapshot.
    fn update(
        &self,
        transform: LayerTransform<'_>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError>;
}

/// The source of a layer.
pub type ProviderConfigLayerSource = Arc<dyn ProviderSource<Arc<ProviderConfigLayerSnapshot>>>;

/// The dependencies of [`ProviderConfigService`].
#[derive(Clone)]
pub struct ProviderConfigServiceDependencies {
    /// The Built-in layer.
    pub zcode_builtin_source: ProviderConfigLayerSource,
    /// The personal layer.
    pub personal_repository: Arc<dyn PersonalProviderConfigRepository>,
}

/// The outcome of creating a personal provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalProviderCreation {
    /// The new provider.
    pub provider_id: String,
}

/// What a new personal provider starts from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CreatePersonalProviderInput {
    /// The template.
    pub template_id: Option<String>,
    /// The instance name.
    pub provider_name: Option<String>,
    /// The locale of the template name.
    pub locale: Option<ProviderTemplateLocale>,
    /// The initial configuration (without group and Built-in members).
    pub initial_config: Option<ProviderConfig>,
}

/// The positional parameters of `savePersonalModelDraft` before `membership`.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonalModelDraft {
    /// The provider.
    pub provider_id: String,
    /// The model id the dialog opened with.
    pub original_model_id: String,
    /// The model id to save under.
    pub next_model_id: String,
    /// The edited configuration.
    pub config: ModelConfig,
    /// The personal revision the dialog was opened on.
    pub expected_personal_revision: String,
    /// Smart (`true`) or manual (`false`) rule; absent keeps the form of the existing rule.
    pub use_recommended_config: Option<bool>,
}

/// The identity fields of a provider rule that a save may change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderOverlayMetadata {
    /// The instance name.
    pub provider_name: Maybe<String>,
    /// The template.
    pub template_id: Maybe<String>,
    /// Whether the provider is enabled.
    pub enabled: Option<bool>,
}

/// The host's own membership facts provided by the facade; a model list reported by the
/// renderer is never accepted.
#[derive(Clone)]
pub struct ProviderModelMembership {
    /// The provider.
    pub provider_id: String,
    /// The inherited (Built-in or template) model ids.
    pub inherited_model_ids: Vec<String>,
    /// The personal revision the facts were taken from.
    pub personal_revision: String,
    /// Checks inside the personal transaction that the published snapshot is not stale; it
    /// sends no network request.
    pub assert_current: Arc<dyn Fn() -> Result<(), ProviderConfigError> + Send + Sync>,
}

impl std::fmt::Debug for ProviderModelMembership {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderModelMembership")
            .field("provider_id", &self.provider_id)
            .field("inherited_model_ids", &self.inherited_model_ids)
            .field("personal_revision", &self.personal_revision)
            .finish()
    }
}

fn failed(message: impl Into<String>) -> ProviderConfigError {
    ProviderConfigError::Failed(message.into())
}

fn assert_membership_current(
    membership: Option<&ProviderModelMembership>,
    provider_id: &str,
    current: &ProviderConfigLayerSnapshot,
) -> Result<(), ProviderConfigError> {
    let Some(membership) = membership else {
        return Ok(());
    };
    (membership.assert_current)()?;
    if membership.provider_id != provider_id || membership.personal_revision != current.revision {
        return Err(failed("Provider Settings membership revision conflict"));
    }
    Ok(())
}

/// The personal root record is only an overlay, not the proof that a provider exists; only an
/// inherited provider may get an overlay created on demand.
fn writable_provider_overlay(
    builtin: &ProviderConfigLayerSnapshot,
    current: &ProviderConfigLayerSnapshot,
    provider_id: &str,
) -> Result<ProviderConfig, ProviderConfigError> {
    if let Some(provider) = current.providers.get(provider_id) {
        return Ok(provider.clone());
    }
    if builtin.providers.has(provider_id) {
        return Ok(ProviderConfig::empty());
    }
    // A deleted custom or template instance has no inherited provider identity; a late
    // operation must not bring it back.
    Err(failed(format!("Provider 不存在: {provider_id}")))
}

/// The personal configuration service.
pub struct ProviderConfigService {
    zcode_builtin_source: ProviderConfigLayerSource,
    personal_repository: Arc<dyn PersonalProviderConfigRepository>,
    listeners: Listeners<str>,
    source_subscriptions: Mutex<Vec<Subscription>>,
    disposed: Arc<AtomicBool>,
}

impl ProviderConfigService {
    /// A service listening to both layers.
    pub fn new(dependencies: ProviderConfigServiceDependencies) -> Self {
        let listeners: Listeners<str> = Listeners::new();
        let disposed = Arc::new(AtomicBool::new(false));
        let emitter = |prefix: &'static str| -> ChangeListener {
            let listeners = listeners.clone();
            let disposed = disposed.clone();
            Arc::new(move |reason: &str| {
                if disposed.load(Ordering::SeqCst) {
                    return;
                }
                let reason = format!("{prefix}:{reason}");
                listeners.emit(if reason.is_empty() {
                    "changed"
                } else {
                    &reason
                });
            })
        };
        let subscriptions = vec![
            dependencies
                .zcode_builtin_source
                .on_did_change(emitter("zcodeBuiltin")),
            dependencies
                .personal_repository
                .on_did_change(emitter("personal")),
        ];
        ProviderConfigService {
            zcode_builtin_source: dependencies.zcode_builtin_source,
            personal_repository: dependencies.personal_repository,
            listeners,
            source_subscriptions: Mutex::new(subscriptions),
            disposed,
        }
    }

    fn assert_not_disposed(&self) -> Result<(), ProviderConfigError> {
        if self.disposed.load(Ordering::SeqCst) {
            Err(failed("ProviderConfigService 已 dispose"))
        } else {
            Ok(())
        }
    }

    /// Only for version migration or a fact source cutover: atomically replaces the whole
    /// personal overlay.
    pub fn replace_personal_config(
        &self,
        config: ProviderConfigLayerUpdate,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        self.assert_not_disposed()?;
        // A full import or distribution differs from a field edit; when the new envelope has no
        // default selection it must be cleared, never inherited from the receiver's old value.
        self.personal_repository
            .update(&mut |_current| Ok(config.clone()), cancel)
    }

    /// Saves the overlay of one provider (fields only; membership changes go through the
    /// explicit domain operations).
    pub fn save_personal_provider_overlay(
        &self,
        provider_id: &str,
        config: &ProviderConfig,
        membership: Option<&ProviderModelMembership>,
        metadata: Option<&ProviderOverlayMetadata>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        assert_non_empty_id("providerId", provider_id)?;
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, provider_id, current)?;
                let builtin = zcode_builtin.providers.get(provider_id);
                let current_personal = current.providers.get(provider_id);
                let current_effective_providers = zcode_builtin.providers.overlay(&current.providers);
                let builtin_is_account =
                    builtin.is_some_and(|builtin| builtin.zhipu_account_access().is_some());
                // The global account switch was withdrawn; the public write boundary refuses new
                // operations, so an invalid state cannot be written after the UI hides it.
                if builtin_is_account && metadata.is_some_and(|metadata| metadata.enabled == Some(false)) {
                    return Err(failed(format!("Account Provider 不允许禁用: {provider_id}")));
                }
                if builtin_is_account && !config.access.is_absent() {
                    // The generic save entry only parses a ProviderConfig; it used to bypass the
                    // personal source schema and let the access of a fixed account provider be
                    // written, until the next read refused the whole file.
                    return Err(failed(format!(
                        "固定 Account Provider 的 Access 只能由 ZCode Built-in Config 声明: {provider_id}"
                    )));
                }
                // An ordinary save used to double as creation, so a late save after deletion
                // could bring an overlay back from nothing. Creation is an explicit domain
                // operation; an ordinary save only updates an existing configuration.
                if current_personal.is_none() && builtin.is_none() {
                    return Err(failed(format!("Personal Provider 尚未创建: {provider_id}")));
                }
                let normalized = match builtin {
                    Some(builtin) => {
                        if config.group.is_value() && config.group != builtin.group {
                            return Err(failed(format!(
                                "Personal Overlay 不能改写 Built-in Provider group: {provider_id}"
                            )));
                        }
                        config.without_group()
                    }
                    None => {
                        let group = match config.group {
                            Maybe::Value(group) => Some(group),
                            _ => current_personal.and_then(|personal| personal.group.value_ref().copied()),
                        };
                        if group != Some(ProviderGroup::StandardPersonal) {
                            return Err(failed(format!(
                                "Personal-only Provider 必须使用 standard-personal group: {provider_id}"
                            )));
                        }
                        config.overlay(&ProviderConfig {
                            group: Maybe::Value(ProviderGroup::StandardPersonal),
                            ..ProviderConfig::empty()
                        })
                    }
                };
                let membership_baseline = builtin
                    .cloned()
                    .or_else(|| resolve_template_baseline(&zcode_builtin, &current.providers, provider_id));
                // An ordinary provider save also keeps the dynamic member order; changing the
                // name must not drop a saved order by the static list.
                let next = normalized.with_model_membership_from(
                    normalize_personal_provider_membership(
                        current_personal,
                        membership_baseline.as_ref(),
                        membership.map(|membership| membership.inherited_model_ids.as_slice()),
                    )?
                    .as_ref(),
                );
                let mut rule = current
                    .providers
                    .get_rule(provider_id)
                    .cloned()
                    .unwrap_or_else(|| ProviderConfigRule::of(provider_id, ProviderConfig::empty()));
                rule.provider_id = provider_id.to_string();
                if let Some(metadata) = metadata {
                    if !metadata.template_id.is_absent() {
                        rule.template_id = metadata.template_id.clone();
                    }
                    if metadata.enabled.is_some() {
                        rule.enabled = metadata.enabled;
                    }
                    if !metadata.provider_name.is_absent() {
                        rule.provider_name = match metadata
                            .provider_name
                            .value_ref()
                            .map(|name| name.trim_matches(is_js_whitespace))
                            .filter(|name| !name.is_empty())
                        {
                            Some(name) => Maybe::Value(name.to_string()),
                            None => Maybe::Null,
                        };
                    }
                }
                rule.config = next;
                let providers = current.providers.set_rule(rule);
                let next_effective_providers = zcode_builtin.providers.overlay(&providers);
                // Older versions may have left providers with the same name. A full check would
                // let those historical problems block saving any unrelated provider; here only a
                // duplicate newly introduced by this rename is refused.
                assert_provider_label_mutation_is_unique(
                    provider_id,
                    &current_effective_providers,
                    &next_effective_providers,
                )?;
                Ok(ProviderConfigLayerUpdate {
                    providers,
                    models: current.models.clone(),
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Creates a personal provider (from a template or empty).
    pub fn create_personal_provider(
        &self,
        input: &CreatePersonalProviderInput,
        cancel: &CancelToken,
    ) -> Result<PersonalProviderCreation, ProviderConfigError> {
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        let template_id = input
            .template_id
            .as_deref()
            .map(|id| id.trim_matches(is_js_whitespace).to_string())
            .filter(|id| !id.is_empty());
        let template = template_id.as_deref().and_then(|id| {
            zcode_builtin
                .provider_templates
                .as_ref()
                .and_then(|templates| templates.get(id))
        });
        if let Some(id) = &template_id
            && template.is_none()
        {
            return Err(failed(format!("Provider Template 不存在: {id}")));
        }
        if input
            .initial_config
            .as_ref()
            .is_some_and(|config| !config.group.is_absent())
        {
            return Err(failed("initialConfig 不能包含 group"));
        }
        if input
            .initial_config
            .as_ref()
            .is_some_and(|config| !config.builtin_model_ids.is_absent())
        {
            return Err(failed("initialConfig 不能包含 builtinModelIds"));
        }
        let mut created_provider_id: Option<String> = None;
        self.update_personal(
            &mut |current| {
                let occupied: HashSet<String> = zcode_builtin
                    .providers
                    .keys()
                    .into_iter()
                    .chain(current.providers.keys())
                    .collect();
                let provider_id = next_personal_provider_id(&occupied, template_id.as_deref());
                created_provider_id = Some(provider_id.clone());
                let effective_providers =
                    resolve_personal_provider_baselines(&zcode_builtin, &current.providers);
                let seed = match (&input.provider_name, template, &template_id) {
                    (Some(name), _, _) => name.clone(),
                    (None, Some(template), Some(id)) => resolve_provider_template_name(
                        id,
                        &template.template_name_map,
                        input.locale.unwrap_or(ProviderTemplateLocale::EnUs),
                    ),
                    _ => "new-provider".to_string(),
                };
                let label = next_personal_provider_label(&seed, &effective_providers);
                let initial = input.initial_config.clone().unwrap_or_default();
                let base = ProviderConfig {
                    group: Maybe::Value(ProviderGroup::StandardPersonal),
                    access: if template_id.is_some() {
                        Maybe::Absent
                    } else {
                        Maybe::Value(ProviderAccessConfig::ApiKey(ApiKeyAccessConfig::default()))
                    },
                    personal_model_ids: Maybe::Value(Vec::new()),
                    model_order: Maybe::Value(Vec::new()),
                    ..ProviderConfig::empty()
                };
                let providers = current.providers.set_rule(ProviderConfigRule {
                    provider_id: provider_id.clone(),
                    template_id: template_id.clone().map_or(Maybe::Absent, Maybe::Value),
                    provider_name: Maybe::Value(label),
                    enabled: None,
                    config: base.overlay(&initial),
                });
                let provider_order = append_current_provider_order(
                    &providers,
                    current.provider_order.as_deref(),
                    &provider_id,
                );
                Ok(ProviderConfigLayerUpdate {
                    providers,
                    models: current.models.clone(),
                    provider_order: Some(provider_order),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )?;
        let provider_id =
            created_provider_id.ok_or_else(|| failed("Personal Provider 创建失败"))?;
        Ok(PersonalProviderCreation { provider_id })
    }

    /// Deletes a personal provider with its exact model rules and its place in the order.
    pub fn delete_personal_provider(
        &self,
        provider_id: &str,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        assert_non_empty_id("providerId", provider_id)?;
        self.update_personal(
            &mut |current| {
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.delete(provider_id),
                    models: current.models.delete_exact_for_provider(provider_id),
                    provider_order: current.provider_order.as_ref().map(|order| {
                        order
                            .iter()
                            .filter(|candidate| *candidate != provider_id)
                            .cloned()
                            .collect()
                    }),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Stores the user's provider order.
    pub fn reorder_personal_providers(
        &self,
        provider_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.clone(),
                    models: current.models.clone(),
                    provider_order: Some(normalize_provider_order(
                        &current.providers,
                        provider_ids,
                    )),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Stores the user's model order of one provider.
    pub fn reorder_personal_models(
        &self,
        provider_id: &str,
        model_ids: &[String],
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        assert_non_empty_id("providerId", provider_id)?;
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, provider_id, current)?;
                let builtin_provider =
                    zcode_builtin
                        .providers
                        .get(provider_id)
                        .cloned()
                        .or_else(|| {
                            resolve_template_baseline(
                                &zcode_builtin,
                                &current.providers,
                                provider_id,
                            )
                        });
                let provider = writable_provider_overlay(&zcode_builtin, current, provider_id)?;
                let inherited = match membership {
                    Some(membership) => membership.inherited_model_ids.clone(),
                    None => builtin_provider
                        .and_then(|provider| provider.builtin_model_ids.value())
                        .unwrap_or_default(),
                };
                let model_order = normalize_model_order(
                    &inherited,
                    &provider
                        .personal_model_ids
                        .value_ref()
                        .cloned()
                        .unwrap_or_default(),
                    model_ids,
                );
                Ok(ProviderConfigLayerUpdate {
                    providers: current
                        .providers
                        .set(provider_id, provider.with_model_order(&model_order)?),
                    models: current.models.clone(),
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Adds a personal model with its exact configuration.
    pub fn add_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        config: &ModelConfig,
        membership: Option<&ProviderModelMembership>,
        use_recommended_config: Option<bool>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let provider_id = normalize_id("providerId", provider_id)?;
        let model_id = normalize_id("modelId", model_id)?;
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, &provider_id, current)?;
                let provider = writable_provider_overlay(&zcode_builtin, current, &provider_id)?;
                let builtin_model_ids = match membership {
                    Some(membership) => membership.inherited_model_ids.clone(),
                    None => resolve_provider_builtin_model_ids(
                        &zcode_builtin,
                        &current.providers,
                        &provider_id,
                    ),
                };
                if builtin_model_ids.contains(&model_id) {
                    return Err(failed(format!("Model 已存在: {provider_id}/{model_id}")));
                }
                let current_model_ids = provider
                    .personal_model_ids
                    .value_ref()
                    .cloned()
                    .unwrap_or_default();
                if current_model_ids.contains(&model_id) {
                    return Err(failed(format!("Model 已存在: {provider_id}/{model_id}")));
                }
                let mut next_model_ids = current_model_ids.clone();
                next_model_ids.push(model_id.clone());
                // Adding must not reorder by the member list, or the order the user saved is
                // lost.
                let model_order = normalize_model_order(
                    &builtin_model_ids,
                    &next_model_ids,
                    &provider
                        .model_order
                        .value_ref()
                        .cloned()
                        .unwrap_or_default(),
                );
                let enabled = ModelConfig {
                    enabled: Maybe::Value(true),
                    ..ModelConfig::empty()
                };
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.set(
                        &provider_id,
                        provider
                            .with_personal_model_ids(&next_model_ids)?
                            .with_model_order(&model_order)?,
                    ),
                    models: current.models.set_exact(
                        &provider_id,
                        &model_id,
                        config.overlay(&enabled),
                        use_recommended_config,
                    )?,
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Renames a personal model.
    pub fn rename_personal_model(
        &self,
        provider_id: &str,
        current_model_id: &str,
        next_model_id: &str,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let provider_id = normalize_id("providerId", provider_id)?;
        let current_id = normalize_id("modelId", current_model_id)?;
        let next_id = normalize_id("modelId", next_model_id)?;
        if current_id == next_id {
            return self.personal_repository.read(cancel);
        }
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, &provider_id, current)?;
                let provider = current.providers.get(&provider_id);
                let builtin_model_ids = match membership {
                    Some(membership) => membership.inherited_model_ids.clone(),
                    None => resolve_provider_builtin_model_ids(
                        &zcode_builtin,
                        &current.providers,
                        &provider_id,
                    ),
                };
                // The inherited ownership guard applies to the facade and to direct calls alike,
                // not only when a dynamic context exists.
                if builtin_model_ids.contains(&current_id) {
                    return Err(failed(format!(
                        "Built-in Model 不能重命名: {provider_id}/{current_id}"
                    )));
                }
                let personal_ids =
                    provider.and_then(|provider| provider.personal_model_ids.value_ref());
                let Some((provider, personal_ids)) = provider
                    .zip(personal_ids)
                    .filter(|(_, ids)| ids.contains(&current_id))
                else {
                    return Err(failed(format!(
                        "Personal Model 不存在: {provider_id}/{current_id}"
                    )));
                };
                if personal_ids.contains(&next_id) || builtin_model_ids.contains(&next_id) {
                    return Err(failed(format!("Model 已存在: {provider_id}/{next_id}")));
                }
                let model_ids = rename_in(personal_ids, &current_id, &next_id);
                let requested_order = rename_in(
                    &provider
                        .model_order
                        .value_ref()
                        .cloned()
                        .unwrap_or_default(),
                    &current_id,
                    &next_id,
                );
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.set(
                        &provider_id,
                        provider
                            .with_personal_model_ids(&model_ids)?
                            .with_model_order(&normalize_model_order(
                                &builtin_model_ids,
                                &model_ids,
                                &requested_order,
                            ))?,
                    ),
                    models: current
                        .models
                        .rename_exact_model(&provider_id, &current_id, &next_id),
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Switches one model on or off without touching its other fields.
    pub fn set_personal_model_enabled(
        &self,
        provider_id: &str,
        model_id: &str,
        enabled: bool,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let id = normalize_id("providerId", provider_id)?;
        let model = normalize_id("modelId", model_id)?;
        let builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, &id, current)?;
                let provider = current.providers.get(&id);
                let inherited = match membership {
                    Some(membership) => membership.inherited_model_ids.clone(),
                    None => resolve_provider_builtin_model_ids(&builtin, &current.providers, &id),
                };
                let personal_has = provider
                    .and_then(|provider| provider.personal_model_ids.value_ref())
                    .is_some_and(|ids| ids.contains(&model));
                if !inherited.contains(&model) && !personal_has {
                    return Err(failed(format!("Model 不存在: {id}/{model}")));
                }
                // Toggling used to reuse the full draft save, which could overwrite other edits
                // or be blocked by the completeness of a fixed configuration. Inside the
                // transaction only the latest `enabled` changes; mode, members and other model
                // fields stay.
                let config = current
                    .models
                    .get_exact(&id, &model)
                    .unwrap_or_default()
                    .overlay(&ModelConfig {
                        enabled: Maybe::Value(enabled),
                        ..ModelConfig::empty()
                    });
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.clone(),
                    models: current.models.set_exact(&id, &model, config, None)?,
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// The only write boundary of the model edit dialog: members, order and the exact rule are
    /// committed in one repository update.
    pub fn save_personal_model_draft(
        &self,
        draft: &PersonalModelDraft,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let PersonalModelDraft {
            provider_id,
            original_model_id,
            next_model_id,
            config,
            expected_personal_revision,
            use_recommended_config,
        } = draft;
        let use_recommended_config = *use_recommended_config;
        let provider_id = normalize_id("providerId", provider_id)?;
        let original_id = normalize_id("modelId", original_model_id)?;
        let next_id = normalize_id("modelId", next_model_id)?;
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, &provider_id, current)?;
                if current.revision != **expected_personal_revision {
                    return Err(failed(format!(
                        "Personal Provider Config revision conflict: expected {expected_personal_revision}, current {}",
                        current.revision
                    )));
                }
                let recommended = use_recommended_config.unwrap_or_else(|| {
                    !current
                        .models
                        .get_exact_rule(&provider_id, &original_id)
                        .is_some_and(|rule| rule.is_manual())
                });
                let provider = current.providers.get(&provider_id);
                let builtin_model_ids = match membership {
                    Some(membership) => membership.inherited_model_ids.clone(),
                    None => resolve_provider_builtin_model_ids(&zcode_builtin, &current.providers, &provider_id),
                };
                let builtin_set: HashSet<&str> = builtin_model_ids.iter().map(String::as_str).collect();
                let renaming = original_id != next_id;
                if renaming && builtin_set.contains(original_id.as_str()) {
                    return Err(failed(format!("Built-in Model 不能重命名: {provider_id}/{original_id}")));
                }
                if renaming && builtin_set.contains(next_id.as_str()) {
                    return Err(failed(format!("Model 已存在: {provider_id}/{next_id}")));
                }
                let personal_model_ids = provider
                    .and_then(|provider| provider.personal_model_ids.value_ref())
                    .cloned()
                    .unwrap_or_default();
                let original_exists =
                    builtin_set.contains(original_id.as_str()) || personal_model_ids.contains(&original_id);
                if !original_exists {
                    return Err(failed(format!("Model 不存在: {provider_id}/{original_id}")));
                }
                if renaming
                    && (personal_model_ids.contains(&next_id) || builtin_set.contains(next_id.as_str()))
                {
                    return Err(failed(format!("Model 已存在: {provider_id}/{next_id}")));
                }

                let mut providers = current.providers.clone();
                let mut models = current.models.clone();
                if renaming {
                    let Some(provider) = provider.filter(|_| personal_model_ids.contains(&original_id))
                    else {
                        return Err(failed(format!(
                            "Personal Model 不存在: {provider_id}/{original_id}"
                        )));
                    };
                    let model_ids = rename_in(&personal_model_ids, &original_id, &next_id);
                    let requested_order = rename_in(
                        &provider.model_order.value_ref().cloned().unwrap_or_default(),
                        &original_id,
                        &next_id,
                    );
                    providers = providers.set(
                        &provider_id,
                        provider.with_personal_model_ids(&model_ids)?.with_model_order(
                            &normalize_model_order(&builtin_model_ids, &model_ids, &requested_order),
                        )?,
                    );
                    models = models.rename_exact_model(&provider_id, &original_id, &next_id);
                }
                models = if recommended && is_structurally_empty(&json_of(&config.to_json())) {
                    models.delete_exact(&provider_id, &next_id)
                } else {
                    models.set_exact(&provider_id, &next_id, config.clone(), Some(recommended))?
                };
                Ok(ProviderConfigLayerUpdate {
                    providers,
                    models,
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Deletes a personal model with its exact rules.
    pub fn delete_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let provider_id = normalize_id("providerId", provider_id)?;
        let model_id = normalize_id("modelId", model_id)?;
        let builtin = self.zcode_builtin_source.read(cancel)?;
        self.update_personal(
            &mut |current| {
                assert_membership_current(membership, &provider_id, current)?;
                let provider = current.providers.get(&provider_id);
                let inherited = match membership {
                    Some(membership) => membership.inherited_model_ids.clone(),
                    None => resolve_provider_builtin_model_ids(
                        &builtin,
                        &current.providers,
                        &provider_id,
                    ),
                };
                if inherited.contains(&model_id) {
                    return Err(failed(format!(
                        "Built-in Model 不能删除: {provider_id}/{model_id}"
                    )));
                }
                let Some((provider, personal_ids)) = provider
                    .and_then(|provider| {
                        provider
                            .personal_model_ids
                            .value_ref()
                            .map(|ids| (provider, ids))
                    })
                    .filter(|(_, ids)| ids.contains(&model_id))
                else {
                    return Err(failed(format!(
                        "Personal Model 不存在: {provider_id}/{model_id}"
                    )));
                };
                let remaining: Vec<String> = personal_ids
                    .iter()
                    .filter(|candidate| **candidate != model_id)
                    .cloned()
                    .collect();
                let model_order = normalize_model_order(
                    &inherited,
                    &remaining,
                    &provider
                        .model_order
                        .value_ref()
                        .cloned()
                        .unwrap_or_default(),
                );
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.set(
                        &provider_id,
                        provider
                            .with_personal_model_ids(&remaining)?
                            .with_model_order(&model_order)?,
                    ),
                    models: current.models.delete_exact(&provider_id, &model_id),
                    provider_order: current.provider_order.clone(),
                    ..ProviderConfigLayerUpdate::default()
                })
            },
            cancel,
        )
    }

    /// Stops listening to the layers.
    pub fn dispose(&self) {
        if self.disposed.swap(true, Ordering::SeqCst) {
            return;
        }
        let subscriptions = std::mem::take(
            &mut *self
                .source_subscriptions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for subscription in subscriptions {
            subscription.unsubscribe();
        }
        self.listeners.clear();
    }

    fn update_personal(
        &self,
        transform: LayerTransform<'_>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        self.assert_not_disposed()?;
        self.personal_repository.update(
            &mut |current| {
                // Providers, models and order only change their own members; sharing one file
                // must not clear the default selection.
                Ok(ProviderConfigLayerUpdate {
                    default_model_selection: current.default_model_selection.clone(),
                    ..transform(current)?
                })
            },
            cancel,
        )
    }
}

impl ProviderSource<Arc<ProviderConfigSnapshot>> for ProviderConfigService {
    fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigSnapshot>, ProviderConfigError> {
        self.assert_not_disposed()?;
        let zcode_builtin = self.zcode_builtin_source.read(cancel)?;
        let personal = self.personal_repository.read(cancel)?;
        let revision = zc_json::stringify::to_string(&Value::Array(vec![
            Value::String(zcode_builtin.revision.clone()),
            Value::String(personal.revision.clone()),
        ]));
        Ok(Arc::new(ProviderConfigSnapshot {
            revision,
            zcode_builtin_revision: zcode_builtin.revision.clone(),
            personal_revision: personal.revision.clone(),
            zcode_builtin_providers: zcode_builtin.providers.clone(),
            zcode_builtin_provider_templates: zcode_builtin
                .provider_templates
                .clone()
                .unwrap_or_default(),
            personal_providers: personal.providers.clone(),
            zcode_builtin_model_rules: zcode_builtin.models.clone(),
            personal_models: personal.models.clone(),
            personal_provider_order: Some(personal.provider_order.clone().unwrap_or_default()),
        }))
    }

    fn on_did_change(&self, listener: ChangeListener) -> Subscription {
        if self.assert_not_disposed().is_err() {
            return Subscription::noop();
        }
        self.listeners.add(listener)
    }
}

fn rename_in(ids: &[String], from: &str, to: &str) -> Vec<String> {
    ids.iter()
        .map(|id| {
            if id == from {
                to.to_string()
            } else {
                id.clone()
            }
        })
        .collect()
}

fn is_structurally_empty(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.values().all(is_structurally_empty),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

fn trimmed_label_key(name: &Maybe<String>) -> Option<String> {
    name.value_ref()
        .map(|name| name.trim_matches(is_js_whitespace).to_lowercase())
}

fn assert_provider_label_mutation_is_unique(
    provider_id: &str,
    current_providers: &ProviderConfigMap,
    next_providers: &ProviderConfigMap,
) -> Result<(), ProviderConfigError> {
    let current_key = current_providers
        .get_rule(provider_id)
        .and_then(|rule| trimmed_label_key(&rule.provider_name));
    let next_label = next_providers
        .get_rule(provider_id)
        .and_then(|rule| rule.provider_name.value_ref())
        .map(|name| name.trim_matches(is_js_whitespace).to_string());
    let next_key = next_label.as_ref().map(|label| label.to_lowercase());
    let Some(next_key) = next_key.filter(|key| !key.is_empty()) else {
        return Ok(());
    };
    if current_key.as_deref() == Some(next_key.as_str()) {
        return Ok(());
    }
    for candidate in next_providers.rules() {
        if candidate.provider_id == provider_id {
            continue;
        }
        if trimmed_label_key(&candidate.provider_name).as_deref() == Some(next_key.as_str()) {
            return Err(failed(format!(
                "Provider 名称已存在: {}",
                next_label.unwrap_or_default()
            )));
        }
    }
    Ok(())
}

fn normalize_personal_provider_membership(
    personal: Option<&ProviderConfig>,
    builtin: Option<&ProviderConfig>,
    inherited_model_ids: Option<&[String]>,
) -> Result<Option<ProviderConfig>, ProviderConfigError> {
    let Some(personal) = personal else {
        return Ok(None);
    };
    let builtin_ids: Vec<String> = match inherited_model_ids {
        Some(ids) => ids.to_vec(),
        None => builtin
            .and_then(|builtin| builtin.builtin_model_ids.value_ref().cloned())
            .unwrap_or_default(),
    };
    let builtin_model_ids = unique_in_order(&builtin_ids);
    let personal_model_ids: Vec<String> = unique_in_order(
        &personal
            .personal_model_ids
            .value_ref()
            .cloned()
            .unwrap_or_default(),
    )
    .into_iter()
    .filter(|model_id| !builtin_model_ids.contains(model_id))
    .collect();
    let mut normalized = personal.with_personal_model_ids(&personal_model_ids)?;
    if let Maybe::Value(model_order) = &personal.model_order {
        normalized = normalized.with_model_order(&normalize_model_order(
            &builtin_model_ids,
            &personal_model_ids,
            model_order,
        ))?;
    }
    Ok(Some(normalized))
}

fn assert_non_empty_id(label: &str, value: &str) -> Result<(), ProviderConfigError> {
    if value.trim_matches(is_js_whitespace).is_empty() {
        return Err(failed(format!("{label} 不能为空")));
    }
    Ok(())
}

fn normalize_id(label: &str, value: &str) -> Result<String, ProviderConfigError> {
    let normalized = value.trim_matches(is_js_whitespace);
    if normalized.is_empty() {
        return Err(failed(format!("{label} 不能为空")));
    }
    Ok(normalized.to_string())
}

fn unique_in_order(values: &[String]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for value in values {
        if !result.contains(value) {
            result.push(value.clone());
        }
    }
    result
}

fn normalize_provider_order(
    personal_providers: &ProviderConfigMap,
    requested: &[String],
) -> Vec<String> {
    let personal_ids: Vec<String> = personal_providers
        .rules()
        .iter()
        .filter(|rule| rule.config.group == Maybe::Value(ProviderGroup::StandardPersonal))
        .map(|rule| rule.provider_id.clone())
        .collect();
    let none: [String; 0] = [];
    resolve_owned_order(&none, &personal_ids, requested)
}

fn append_current_provider_order(
    personal_providers: &ProviderConfigMap,
    current_order: Option<&[String]>,
    added_provider_id: &str,
) -> Vec<String> {
    let current = normalize_provider_order(personal_providers, current_order.unwrap_or_default());
    let mut requested: Vec<String> = current
        .into_iter()
        .filter(|provider_id| provider_id != added_provider_id)
        .collect();
    requested.push(added_provider_id.to_string());
    normalize_provider_order(personal_providers, &requested)
}

fn normalize_model_order(
    builtin_model_ids: &[String],
    personal_model_ids: &[String],
    requested: &[String],
) -> Vec<String> {
    resolve_owned_order(builtin_model_ids, personal_model_ids, requested)
}

fn next_personal_provider_id(occupied: &HashSet<String>, template_id: Option<&str>) -> String {
    let base = template_id
        .map(normalize_provider_id_seed)
        .unwrap_or_else(|| "new-provider".to_string());
    if !occupied.contains(&base) {
        return base;
    }
    (2..)
        .map(|suffix| format!("{base}-{suffix}"))
        .find(|candidate| !occupied.contains(candidate))
        .expect("an unbounded suffix sequence always finds a free id")
}

fn normalize_provider_id_seed(value: &str) -> String {
    let lowered = value.trim_matches(is_js_whitespace).to_lowercase();
    let mut replaced = String::with_capacity(lowered.len());
    let mut in_run = false;
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            replaced.push(ch);
            in_run = false;
        } else if !in_run {
            replaced.push('-');
            in_run = true;
        }
    }
    let trimmed = replaced.trim_matches('-');
    if trimmed.is_empty() {
        "new-provider".to_string()
    } else {
        trimmed.to_string()
    }
}

fn resolve_personal_provider_baselines(
    zcode_builtin: &ProviderConfigLayerSnapshot,
    personal_providers: &ProviderConfigMap,
) -> ProviderConfigMap {
    let personal = personal_providers.map_configs(|config, _, rule| {
        let template = rule
            .template_id
            .value_ref()
            .filter(|id| !id.is_empty())
            .and_then(|id| {
                zcode_builtin
                    .provider_templates
                    .as_ref()
                    .and_then(|templates| templates.get(id))
            });
        match template {
            Some(template) => template.config.overlay(config),
            None => config.clone(),
        }
    });
    zcode_builtin.providers.overlay(&personal)
}

fn resolve_template_baseline(
    builtin: &ProviderConfigLayerSnapshot,
    providers: &ProviderConfigMap,
    provider_id: &str,
) -> Option<ProviderConfig> {
    let template_id = providers
        .get_rule(provider_id)?
        .template_id
        .value_ref()
        .filter(|id| !id.is_empty())?;
    builtin
        .provider_templates
        .as_ref()?
        .get(template_id)
        .map(|template| template.config.clone())
}

fn resolve_provider_builtin_model_ids(
    builtin: &ProviderConfigLayerSnapshot,
    personal_providers: &ProviderConfigMap,
    provider_id: &str,
) -> Vec<String> {
    if let Some(ids) = builtin
        .providers
        .get(provider_id)
        .and_then(|provider| provider.builtin_model_ids.value_ref())
    {
        return ids.clone();
    }
    resolve_template_baseline(builtin, personal_providers, provider_id)
        .and_then(|template| template.builtin_model_ids.value())
        .unwrap_or_default()
}

fn next_personal_provider_label(seed: &str, providers: &ProviderConfigMap) -> String {
    let trimmed = seed.trim_matches(is_js_whitespace);
    let base = if trimmed.is_empty() {
        "new-provider"
    } else {
        trimmed
    };
    let labels: HashSet<String> = providers
        .rules()
        .iter()
        .filter_map(|rule| trimmed_label_key(&rule.provider_name))
        .filter(|label| !label.is_empty())
        .collect();
    if !labels.contains(&base.to_lowercase()) {
        return base.to_string();
    }
    (2..)
        .map(|suffix| format!("{base} {suffix}"))
        .find(|candidate| !labels.contains(&candidate.to_lowercase()))
        .expect("an unbounded suffix sequence always finds a free label")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_id_seeds_are_slugs() {
        let cases = [
            ("OpenRouter", "openrouter"),
            ("  My Provider!! v2 ", "my-provider-v2"),
            ("---", "new-provider"),
            ("Zhipu智谱", "zhipu"),
        ];
        for (seed, expected) in cases {
            assert_eq!(normalize_provider_id_seed(seed), expected, "{seed}");
        }
        let occupied: HashSet<String> = ["openrouter".to_string(), "openrouter-2".to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            next_personal_provider_id(&occupied, Some("OpenRouter")),
            "openrouter-3"
        );
        assert_eq!(next_personal_provider_id(&occupied, None), "new-provider");
    }

    #[test]
    fn labels_get_a_numeric_suffix_without_case() {
        let providers = ProviderConfigMap::new([
            ProviderConfigRule {
                provider_name: Maybe::Value("OpenRouter".to_string()),
                ..ProviderConfigRule::of("a", ProviderConfig::empty())
            },
            ProviderConfigRule {
                provider_name: Maybe::Value(" openrouter 2 ".to_string()),
                ..ProviderConfigRule::of("b", ProviderConfig::empty())
            },
        ])
        .expect("unique ids");
        assert_eq!(
            next_personal_provider_label("openrouter", &providers),
            "openrouter 3"
        );
        assert_eq!(
            next_personal_provider_label("  ", &providers),
            "new-provider"
        );
    }

    #[test]
    fn structural_emptiness_ignores_nested_empty_objects_only() {
        assert!(is_structurally_empty(
            &serde_json::json!({"properties": {"inputFormat": {}}})
        ));
        assert!(!is_structurally_empty(
            &serde_json::json!({"enabled": null})
        ));
        assert!(!is_structurally_empty(
            &serde_json::json!({"enabled": false})
        ));
        assert!(is_structurally_empty(&serde_json::json!({"values": []})));
    }
}
