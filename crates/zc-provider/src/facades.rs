//! Port of `packages/provider/src/facades.ts`: the settings facade and the model selection facade
//! that project the registry service snapshot for the UI and route settings writes.
//!
//! Differences from the TypeScript:
//! - The structural `ProviderRegistryFacadeSource` and `ProviderSettingsMutationTarget` are
//!   traits; every write blocks and takes a cancel token. The optional `refreshSources` is a
//!   default method returning `None` (not provided).
//! - The view interfaces are serde structs whose field order is the key order the TypeScript
//!   object literals write (the settings provider view also carries `templateConfig`, which the
//!   TypeScript writes although its interface does not name it).
//! - The per-provider promise chain of `#mutateProvider` is a per-provider mutex: mutations of
//!   one provider run one after the other, `wait_for_provider_operations` waits for the running
//!   one.
//! - `ResolveModelConfigInput` (a union told apart by `"personalConfig" in input`) is an enum.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use zc_json::Maybe;
use zc_rt::CancelToken;
use zc_shared::model_selection::SelectionIssue;

use crate::account_provider_state::{AccountProviderState, AccountProviderStates};
use crate::config::model_config::{
    ModelConfig, ModelConfigObject, ModelConfigRuleResolutionInput, ModelConfigRules,
};
use crate::config::provider_config::{
    ProviderConfig, ProviderConfigMap, ProviderConfigObject, ProviderConfigRule, ProviderGroup,
    ProviderTemplateLocale, ProviderTemplateMap, ProviderTemplateNameMap, ProviderVisibility,
    json_of,
};
use crate::config::schema::{parse_model_config, parse_provider_config};
use crate::config::schema_validation::ProviderConfigError;
use crate::config_overlay::{ConfigOverlay, ConfigValidationIssue};
use crate::config_service::{
    CreatePersonalProviderInput, PersonalModelDraft, PersonalProviderCreation,
    ProviderModelMembership, ProviderOverlayMetadata,
};
use crate::effective_model_selection::{
    LegacyReasoningLevelLookup, ModelSelectionProviderClassifier, ModelSelectionProviderKind,
    ResolveEffectiveModelSelectionInput, resolve_effective_model_selection,
};
use crate::model_selection_config::{
    ResolveInitialModelSelectionInput, resolve_initial_model_selection,
};
use crate::registry::{ModelSelection, ProviderRegistryView};
use crate::registry_service::{
    ProviderRegistryService, ProviderRegistryServiceChangedEvent, ProviderRegistryServiceSnapshot,
};
use crate::resolver::{
    Provider, ProviderConfigResolution, RegistryModelConfigObject, RegistryProviderConfigObject,
    ResolvedModelSource, ResolvedProvider, serialize_registry_model_config,
    serialize_registry_provider_config,
};
use crate::sources::Subscription;

fn failed(message: impl Into<String>) -> ProviderConfigError {
    ProviderConfigError::Failed(message.into())
}

/// What the facades read from the registry service.
pub trait ProviderRegistryFacadeSource: Send + Sync {
    /// The last published snapshot.
    fn get_snapshot(&self) -> Option<Arc<ProviderRegistryServiceSnapshot>>;

    /// The registry view.
    fn get_view(&self) -> Arc<ProviderRegistryView>;

    /// Requests a refresh and waits for its snapshot.
    fn refresh(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError>;

    /// Calls `listener` after every published change.
    fn on_did_change(
        &self,
        listener: Arc<dyn Fn(&ProviderRegistryServiceChangedEvent) + Send + Sync>,
    ) -> Subscription;
}

impl ProviderRegistryFacadeSource for ProviderRegistryService {
    fn get_snapshot(&self) -> Option<Arc<ProviderRegistryServiceSnapshot>> {
        ProviderRegistryService::get_snapshot(self)
    }

    fn get_view(&self) -> Arc<ProviderRegistryView> {
        ProviderRegistryService::get_view(self)
    }

    fn refresh(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError> {
        ProviderRegistryService::refresh(self, Some(reason), cancel)
    }

    fn on_did_change(
        &self,
        listener: Arc<dyn Fn(&ProviderRegistryServiceChangedEvent) + Send + Sync>,
    ) -> Subscription {
        ProviderRegistryService::on_did_change(self, listener)
    }
}

/// Where the settings facade writes.
pub trait ProviderSettingsMutationTarget: Send + Sync {
    /// Creates a personal provider.
    fn create_personal_provider(
        &self,
        input: &CreatePersonalProviderInput,
        cancel: &CancelToken,
    ) -> Result<PersonalProviderCreation, ProviderConfigError>;

    /// Saves a provider overlay.
    fn save_personal_provider_overlay(
        &self,
        provider_id: &str,
        config: &ProviderConfig,
        membership: Option<&ProviderModelMembership>,
        metadata: Option<&ProviderOverlayMetadata>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Deletes a personal provider.
    fn delete_personal_provider(
        &self,
        provider_id: &str,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Stores the provider order.
    fn reorder_personal_providers(
        &self,
        provider_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Stores the model order of a provider.
    fn reorder_personal_models(
        &self,
        provider_id: &str,
        model_ids: &[String],
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Adds a personal model.
    fn add_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        config: &ModelConfig,
        membership: Option<&ProviderModelMembership>,
        use_recommended_config: Option<bool>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Renames a personal model.
    fn rename_personal_model(
        &self,
        provider_id: &str,
        current_model_id: &str,
        next_model_id: &str,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Deletes a personal model.
    fn delete_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Saves the model edit dialog.
    fn save_personal_model_draft(
        &self,
        draft: &PersonalModelDraft,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Switches a model on or off.
    fn set_personal_model_enabled(
        &self,
        provider_id: &str,
        model_id: &str,
        enabled: bool,
        membership: Option<&ProviderModelMembership>,
        cancel: &CancelToken,
    ) -> Result<(), ProviderConfigError>;

    /// Refreshes the registry.
    fn refresh(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError>;

    /// Re-reads the upstream facts, then refreshes the registry; `None` when not provided.
    fn refresh_sources(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Option<Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError>> {
        let _ = (reason, cancel);
        None
    }
}

/// The literal `"candidate"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CandidateKind {
    /// `"candidate"`
    #[default]
    #[serde(rename = "candidate")]
    Candidate,
}

/// A model of the settings view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettingsModelCandidateView {
    /// `"candidate"`.
    pub kind: CandidateKind,
    /// The model.
    pub model_id: String,
    /// The model is a Built-in member.
    pub builtin: bool,
    /// The configuration of the Built-in rules.
    pub effective_builtin_config: ModelConfigObject,
    /// The user's exact configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_exact_config: Option<ModelConfigObject>,
    /// Smart (`true`) or manual (`false`) exact rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_recommended_config: Option<bool>,
    /// The effective configuration.
    pub effective_config: ModelConfigObject,
    /// The model is enabled.
    pub enabled: bool,
    /// The model can execute.
    pub executable: bool,
    /// The model can be selected.
    pub selectable: bool,
    /// What keeps the model from the registry.
    pub issues: Vec<ConfigValidationIssue>,
}

/// A model of the settings view.
pub type ProviderSettingsModelView = ProviderSettingsModelCandidateView;

/// A model configuration preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConfigResolution {
    /// What the rules below the edited layer give.
    pub inherited_config: ModelConfigObject,
    /// The effective configuration.
    pub effective_config: ModelConfigObject,
    /// What keeps the configuration from being complete.
    pub issues: Vec<ConfigValidationIssue>,
}

/// What to preview.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolveModelConfigInput {
    /// The saved configuration of a model.
    Saved {
        /// The provider.
        provider_id: String,
        /// The model.
        model_id: String,
    },
    /// A smart configuration draft.
    Draft {
        /// The provider.
        provider_id: String,
        /// The model id the dialog opened with.
        original_model_id: String,
        /// The model id of the draft.
        model_id: String,
        /// The draft configuration.
        personal_config: ModelConfigObject,
    },
}

/// The model edit dialog's save.
#[derive(Debug, Clone, PartialEq)]
pub struct SavePersonalModelDraftInput {
    /// The provider.
    pub provider_id: String,
    /// The model id the dialog opened with.
    pub original_model_id: String,
    /// The model id to save under.
    pub next_model_id: String,
    /// The edited configuration.
    pub personal_config: ModelConfigObject,
    /// Smart or manual rule.
    pub use_recommended_config: Option<bool>,
    /// The registry revision the dialog was opened on.
    pub based_on_revision: i64,
}

/// A provider of the settings view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettingsProviderView {
    /// The provider.
    pub provider_id: String,
    /// The instance name.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub provider_name: Maybe<String>,
    /// The template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    /// The provider is enabled.
    pub enabled: bool,
    /// The live account state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_state: Option<AccountProviderState>,
    /// The effective configuration has entered the registry and can be used for selection and
    /// creation.
    pub executable: bool,
    /// The template's configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_config: Option<ProviderConfigObject>,
    /// The Built-in layers alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_builtin_config: Option<ProviderConfigObject>,
    /// The personal overlay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_config: Option<ProviderConfigObject>,
    /// The effective configuration.
    pub effective_config: ProviderConfigObject,
    /// What keeps the provider from the registry.
    pub issues: Vec<ConfigValidationIssue>,
    /// The models.
    pub models: Vec<ProviderSettingsModelView>,
}

/// A template of the settings view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettingsTemplateView {
    /// The template.
    pub template_id: String,
    /// The localized names.
    pub template_name_map: ProviderTemplateNameMap,
    /// The template's configuration.
    pub config: ProviderConfigObject,
}

/// The settings view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettingsView {
    /// The registry revision.
    pub revision: i64,
    /// The Built-in templates.
    pub provider_templates: Vec<ProviderSettingsTemplateView>,
    /// The order of the personal providers.
    pub provider_order: Vec<String>,
    /// The visible providers.
    pub providers: Vec<ProviderSettingsProviderView>,
}

/// The result of creating a provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettingsCreationResult {
    /// The new provider.
    pub provider_id: String,
    /// The view after the creation.
    pub view: ProviderSettingsView,
}

/// A model of the selection view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionModelView {
    /// The model.
    pub model_id: String,
    /// The complete configuration.
    pub config: RegistryModelConfigObject,
}

/// A provider of the selection view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionProviderView {
    /// The provider.
    pub provider_id: String,
    /// The instance name.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub provider_name: Maybe<String>,
    /// The template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    /// The complete configuration.
    pub config: RegistryProviderConfigObject,
    /// The models.
    pub models: Vec<ModelSelectionModelView>,
}

/// The selection the selection view resolves.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSelectionViewInput {
    /// The stored selection.
    pub selection: Option<ModelSelection>,
}

/// The model selection view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionView {
    /// The registry revision.
    pub revision: i64,
    /// The visible registry providers.
    pub providers: Vec<ModelSelectionProviderView>,
    /// The initial recommendation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_selection: Option<ModelSelection>,
    /// The resolved selection (`null` when it cannot be used; absent without an input).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub effective_selection: Maybe<ModelSelection>,
    /// Why the selection cannot be executed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_issue: Option<SelectionIssue>,
}

/// What a new personal provider starts from, as the renderer sends it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CreatePersonalProviderViewInput {
    /// The template.
    pub template_id: Option<String>,
    /// The instance name.
    pub provider_name: Option<String>,
    /// The locale of the template name.
    pub locale: Option<ProviderTemplateLocale>,
    /// The initial configuration data.
    pub initial_config: Option<ProviderConfigObject>,
}

/// The settings facade.
pub struct ProviderSettingsFacade {
    source: Arc<dyn ProviderRegistryFacadeSource>,
    mutations: Option<Arc<dyn ProviderSettingsMutationTarget>>,
    provider_mutation_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl ProviderSettingsFacade {
    /// A facade over `source`, writing through `mutations`.
    pub fn new(
        source: Arc<dyn ProviderRegistryFacadeSource>,
        mutations: Option<Arc<dyn ProviderSettingsMutationTarget>>,
    ) -> Self {
        ProviderSettingsFacade {
            source,
            mutations,
            provider_mutation_locks: Mutex::new(HashMap::new()),
        }
    }

    /// The settings view of the current snapshot.
    pub fn get_view(&self) -> Result<ProviderSettingsView, ProviderConfigError> {
        settings_view_of(self.source.as_ref())
    }

    /// Refreshes (re-reading the sources when the target can) and returns the view.
    pub fn refresh(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        let refreshed = self
            .mutations
            .as_ref()
            .and_then(|mutations| mutations.refresh_sources(&format!("settings:{reason}"), cancel));
        match refreshed {
            Some(result) => {
                result?;
            }
            None => {
                self.source.refresh(reason, cancel)?;
            }
        }
        self.get_view()
    }

    /// Previews the configuration of a model.
    pub fn resolve_model_config(
        &self,
        input: &ResolveModelConfigInput,
    ) -> Result<ModelConfigResolution, ProviderConfigError> {
        let snapshot = require_snapshot(self.source.as_ref())?;
        let (provider_id, model_id) = match input {
            ResolveModelConfigInput::Saved {
                provider_id,
                model_id,
            }
            | ResolveModelConfigInput::Draft {
                provider_id,
                model_id,
                ..
            } => (provider_id.as_str(), model_id.as_str()),
        };
        let provider = require_effective_provider(&snapshot, provider_id)?;
        let resolution_input = resolution_input_of(provider, provider_id, model_id);
        let issue_path = [
            "providers".to_string(),
            provider_id.to_string(),
            "models".to_string(),
            model_id.to_string(),
        ];
        let ResolveModelConfigInput::Draft {
            original_model_id,
            personal_config,
            ..
        } = input
        else {
            let model_rules = ModelConfigRules::compose_effective(
                &snapshot.config.zcode_builtin_model_rules,
                &snapshot.config.personal_models,
            );
            let config = model_rules.resolve(&resolution_input)?;
            return Ok(ModelConfigResolution {
                inherited_config: config.to_json(),
                effective_config: config.to_json(),
                issues: config.validate_complete(&issue_path),
            });
        };

        let personal_config = parse_model_config(&json_of(personal_config))?;
        let inherited_config = snapshot
            .config
            .zcode_builtin_model_rules
            .resolve(&resolution_input)?;
        let mut personal_rules = snapshot.config.personal_models.clone();
        if original_model_id != model_id {
            personal_rules =
                personal_rules.rename_exact_model(provider_id, original_model_id, model_id);
        }
        // This entry previews a smart configuration draft; the fixed mode asks for no
        // recommendation, and turning it on again must not keep the old fixed mark.
        personal_rules =
            personal_rules.set_exact(provider_id, model_id, personal_config, Some(true))?;
        let config = ModelConfigRules::compose_effective(
            &snapshot.config.zcode_builtin_model_rules,
            &personal_rules,
        )
        .resolve(&resolution_input)?;
        Ok(ModelConfigResolution {
            inherited_config: inherited_config.to_json(),
            effective_config: config.to_json(),
            issues: config.validate_complete(&issue_path),
        })
    }

    /// Calls `listener` with the new view after every published change.
    pub fn on_did_change(
        &self,
        listener: Arc<dyn Fn(&ProviderSettingsView) + Send + Sync>,
    ) -> Subscription {
        let source = self.source.clone();
        self.source.on_did_change(Arc::new(
            move |_event: &ProviderRegistryServiceChangedEvent| {
                if let Ok(view) = settings_view_of(source.as_ref()) {
                    listener(&view);
                }
            },
        ))
    }

    /// Creates a personal provider and returns its id with the new view.
    pub fn create_personal_provider(
        &self,
        input: &CreatePersonalProviderViewInput,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsCreationResult, ProviderConfigError> {
        let target = self.target()?;
        let initial_config = match &input.initial_config {
            Some(config) => Some(parse_provider_config(&json_of(config))?),
            None => None,
        };
        let result = target.create_personal_provider(
            &CreatePersonalProviderInput {
                template_id: input.template_id.clone().filter(|id| !id.is_empty()),
                provider_name: input.provider_name.clone().filter(|name| !name.is_empty()),
                locale: input.locale,
                initial_config,
            },
            cancel,
        )?;
        target.refresh("settings:create-provider", cancel)?;
        Ok(ProviderSettingsCreationResult {
            provider_id: result.provider_id,
            view: self.get_view()?,
        })
    }

    /// Saves a provider overlay.
    pub fn save_personal_provider_overlay(
        &self,
        provider_id: &str,
        config: &ProviderConfigObject,
        metadata: Option<&ProviderOverlayMetadata>,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "save-provider", cancel, |target| {
            let parsed = parse_provider_config(&json_of(config))?;
            let membership = self.model_membership(provider_id, None)?;
            target.save_personal_provider_overlay(
                provider_id,
                &parsed,
                Some(&membership),
                metadata,
                cancel,
            )
        })
    }

    /// Deletes a personal provider.
    pub fn delete_personal_provider(
        &self,
        provider_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "delete-provider", cancel, |target| {
            target.delete_personal_provider(provider_id, cancel)
        })
    }

    /// Stores the provider order.
    pub fn reorder_personal_providers(
        &self,
        provider_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate("reorder-providers", cancel, |target| {
            target.reorder_personal_providers(provider_ids, cancel)
        })
    }

    /// Stores the model order of a provider.
    pub fn reorder_personal_models(
        &self,
        provider_id: &str,
        model_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "reorder-models", cancel, |target| {
            let membership = self.model_membership(provider_id, None)?;
            target.reorder_personal_models(provider_id, model_ids, Some(&membership), cancel)
        })
    }

    /// Adds a personal model.
    pub fn add_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        config: &ModelConfigObject,
        use_recommended_config: Option<bool>,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "add-model", cancel, |target| {
            let parsed = parse_model_config(&json_of(config))?;
            let membership = self.model_membership(provider_id, None)?;
            target.add_personal_model(
                provider_id,
                model_id,
                &parsed,
                Some(&membership),
                use_recommended_config,
                cancel,
            )
        })
    }

    /// Renames a personal model.
    pub fn rename_personal_model(
        &self,
        provider_id: &str,
        current_model_id: &str,
        next_model_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "rename-model", cancel, |target| {
            let membership = self.model_membership(provider_id, None)?;
            target.rename_personal_model(
                provider_id,
                current_model_id,
                next_model_id,
                Some(&membership),
                cancel,
            )
        })
    }

    /// Deletes a personal model.
    pub fn delete_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "delete-personal-model", cancel, |target| {
            let membership = self.model_membership(provider_id, None)?;
            target.delete_personal_model(provider_id, model_id, Some(&membership), cancel)
        })
    }

    /// Saves the model edit dialog against the registry revision it was opened on.
    pub fn save_personal_model_draft(
        &self,
        input: &SavePersonalModelDraftInput,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(&input.provider_id, "save-model-draft", cancel, |target| {
            let snapshot = require_snapshot(self.source.as_ref())?;
            if snapshot.registry.revision != input.based_on_revision {
                return Err(failed(format!(
                    "Provider Settings revision conflict: expected {}, current {}",
                    input.based_on_revision, snapshot.registry.revision
                )));
            }
            let parsed_config = parse_model_config(&json_of(&input.personal_config))?;
            let membership = self.model_membership(&input.provider_id, Some(snapshot.clone()))?;
            target.save_personal_model_draft(
                &PersonalModelDraft {
                    provider_id: input.provider_id.clone(),
                    original_model_id: input.original_model_id.clone(),
                    next_model_id: input.next_model_id.clone(),
                    config: parsed_config,
                    expected_personal_revision: snapshot.config.personal_revision.clone(),
                    use_recommended_config: input.use_recommended_config,
                },
                Some(&membership),
                cancel,
            )
        })
    }

    /// Switches a model on or off.
    pub fn set_personal_model_enabled(
        &self,
        provider_id: &str,
        model_id: &str,
        enabled: bool,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.mutate_provider(provider_id, "set-model-enabled", cancel, |target| {
            let membership = self.model_membership(provider_id, None)?;
            target.set_personal_model_enabled(
                provider_id,
                model_id,
                enabled,
                Some(&membership),
                cancel,
            )
        })
    }

    /// Waits for the running mutation of `provider_id`.
    pub fn wait_for_provider_operations(&self, provider_id: &str) {
        let lock = self.provider_lock(provider_id);
        drop(lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    }

    fn target(&self) -> Result<&Arc<dyn ProviderSettingsMutationTarget>, ProviderConfigError> {
        self.mutations
            .as_ref()
            .ok_or_else(|| failed("ProviderSettingsFacade 未配置写入目标"))
    }

    fn model_membership(
        &self,
        provider_id: &str,
        snapshot: Option<Arc<ProviderRegistryServiceSnapshot>>,
    ) -> Result<ProviderModelMembership, ProviderConfigError> {
        let snapshot = match snapshot {
            Some(snapshot) => snapshot,
            None => require_snapshot(self.source.as_ref())?,
        };
        let provider = snapshot
            .resolution
            .resolved_providers
            .iter()
            .find(|item| item.provider_id == provider_id)
            .ok_or_else(|| failed(format!("Provider 不存在: {provider_id}")))?;
        // Configured members and executable models are different lists: disabled, unentitled
        // and incomplete models can still be edited. An empty or replaced account list is also
        // used as it is and never united with the static Built-in list again.
        let inherited_model_ids = provider
            .models
            .iter()
            .filter(|model| model.source == ResolvedModelSource::Builtin)
            .map(|model| model.model_id.clone())
            .collect();
        let source = self.source.clone();
        let expected = snapshot.clone();
        Ok(ProviderModelMembership {
            provider_id: provider_id.to_string(),
            inherited_model_ids,
            personal_revision: snapshot.config.personal_revision.clone(),
            assert_current: Arc::new(move || {
                let current = source.get_snapshot();
                if current
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &expected))
                {
                    Ok(())
                } else {
                    Err(failed("Provider Settings snapshot revision conflict"))
                }
            }),
        })
    }

    fn mutate(
        &self,
        reason: &str,
        cancel: &CancelToken,
        operation: impl FnOnce(&dyn ProviderSettingsMutationTarget) -> Result<(), ProviderConfigError>,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        let target = self.target()?;
        operation(target.as_ref())?;
        target.refresh(&format!("settings:{reason}"), cancel)?;
        self.get_view()
    }

    fn provider_lock(&self, provider_id: &str) -> Arc<Mutex<()>> {
        self.provider_mutation_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(provider_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    fn mutate_provider(
        &self,
        provider_id: &str,
        reason: &str,
        cancel: &CancelToken,
        operation: impl FnOnce(&dyn ProviderSettingsMutationTarget) -> Result<(), ProviderConfigError>,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        let lock = self.provider_lock(provider_id);
        let _serialized = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        self.mutate(reason, cancel, operation)
    }
}

/// Maps a stored selection to the version the TypeScript callback receives with the snapshot.
pub type LegacyReasoningLevelResolver =
    Arc<dyn Fn(&ProviderRegistryServiceSnapshot, &ModelSelection) -> Option<String> + Send + Sync>;

/// The provider classifier a facade keeps.
pub type SharedProviderClassifier = Arc<dyn Fn(&str) -> ModelSelectionProviderKind + Send + Sync>;

/// The model selection facade.
pub struct ModelSelectionFacade {
    source: Arc<dyn ProviderRegistryFacadeSource>,
    classify_provider: SharedProviderClassifier,
    resolve_legacy_reasoning_level: Option<LegacyReasoningLevelResolver>,
}

impl ModelSelectionFacade {
    /// A facade over `source`; `classify_provider` defaults to "every provider is ordinary".
    pub fn new(
        source: Arc<dyn ProviderRegistryFacadeSource>,
        classify_provider: Option<SharedProviderClassifier>,
        resolve_legacy_reasoning_level: Option<LegacyReasoningLevelResolver>,
    ) -> Self {
        ModelSelectionFacade {
            source,
            classify_provider: classify_provider
                .unwrap_or_else(|| Arc::new(|_: &str| ModelSelectionProviderKind::Ordinary)),
            resolve_legacy_reasoning_level,
        }
    }

    /// The selection view.
    pub fn get_view(
        &self,
        configured_default: Option<&ModelSelection>,
        revision: Option<i64>,
        input: Option<&ModelSelectionViewInput>,
    ) -> Result<ModelSelectionView, ProviderConfigError> {
        selection_view_of(
            self.source.as_ref(),
            self.classify_provider.as_ref(),
            self.resolve_legacy_reasoning_level.as_ref(),
            configured_default,
            revision,
            input,
        )
    }

    /// Calls `listener` with the new view after every published change.
    pub fn on_did_change(
        &self,
        listener: Arc<dyn Fn(&ModelSelectionView) + Send + Sync>,
    ) -> Subscription {
        let source = self.source.clone();
        let classify = self.classify_provider.clone();
        let legacy = self.resolve_legacy_reasoning_level.clone();
        self.source.on_did_change(Arc::new(
            move |_event: &ProviderRegistryServiceChangedEvent| {
                if let Ok(view) = selection_view_of(
                    source.as_ref(),
                    classify.as_ref(),
                    legacy.as_ref(),
                    None,
                    None,
                    None,
                ) {
                    listener(&view);
                }
            },
        ))
    }
}

fn selection_view_of(
    source: &dyn ProviderRegistryFacadeSource,
    classify_provider: &(dyn Fn(&str) -> ModelSelectionProviderKind + Send + Sync),
    resolve_legacy: Option<&LegacyReasoningLevelResolver>,
    configured_default: Option<&ModelSelection>,
    revision: Option<i64>,
    input: Option<&ModelSelectionViewInput>,
) -> Result<ModelSelectionView, ProviderConfigError> {
    // Account facts and candidates come from the same applied snapshot; the latest settings are
    // never paired with an old registry.
    let snapshot = match input {
        Some(_) => Some(require_snapshot(source)?),
        None => source.get_snapshot(),
    };
    let registry = match &snapshot {
        Some(snapshot) => snapshot.registry.clone(),
        None => source.get_view(),
    };
    let legacy_closure = snapshot
        .as_ref()
        .zip(resolve_legacy)
        .map(|(snapshot, resolve)| {
            let snapshot = snapshot.clone();
            let resolve = resolve.clone();
            move |selection: &ModelSelection| resolve(&snapshot, selection)
        });
    let legacy: Option<LegacyReasoningLevelLookup<'_>> = legacy_closure
        .as_ref()
        .map(|closure| closure as LegacyReasoningLevelLookup<'_>);
    let ordinary = |_: &str| ModelSelectionProviderKind::Ordinary;
    // The default preference only normalizes its level; it never rewrites the account identity
    // or the saved configuration.
    let normalized_default: Option<ModelSelection> = match (configured_default, legacy) {
        (Some(default), Some(legacy)) => {
            resolve_effective_model_selection(&ResolveEffectiveModelSelectionInput {
                selection: Some(default),
                registry: &registry,
                account_states: None,
                classify_provider: &ordinary,
                resolve_legacy_reasoning_level: Some(legacy),
            })
            .effective_selection
        }
        (default, _) => default.cloned(),
    };
    let initial = resolve_initial_model_selection(&ResolveInitialModelSelectionInput {
        configured_default: normalized_default.as_ref(),
        registry: &registry,
    });
    let mut view = ModelSelectionView {
        revision: revision.unwrap_or(registry.revision),
        providers: registry
            .providers
            .iter()
            .filter(|provider| {
                provider.config.complete().visibility != Maybe::Value(ProviderVisibility::Hidden)
            })
            .map(project_model_selection_provider_view)
            .collect(),
        preferred_selection: initial.selection().cloned(),
        effective_selection: Maybe::Absent,
        selection_issue: None,
    };
    if let Some(input) = input {
        let classify: ModelSelectionProviderClassifier<'_> = classify_provider;
        let resolved = resolve_effective_model_selection(&ResolveEffectiveModelSelectionInput {
            selection: input.selection.as_ref(),
            registry: &registry,
            account_states: snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.account.states.as_ref()),
            classify_provider: classify,
            resolve_legacy_reasoning_level: legacy,
        });
        view.effective_selection = Maybe::from_nullable(resolved.effective_selection);
        view.selection_issue = resolved.selection_issue;
    }
    Ok(view)
}

/// Projects one provider that entered the registry as a standard model selection candidate;
/// the caller owns the product scope.
pub fn project_model_selection_provider_view(provider: &Provider) -> ModelSelectionProviderView {
    ModelSelectionProviderView {
        provider_id: provider.provider_id.clone(),
        provider_name: provider.provider_name.clone(),
        template_id: provider.template_id.clone(),
        config: serialize_registry_provider_config(&provider.config),
        models: provider
            .models
            .iter()
            .map(|model| ModelSelectionModelView {
                model_id: model.model_id.clone(),
                config: serialize_registry_model_config(&model.config),
            })
            .collect(),
    }
}

fn require_snapshot(
    source: &dyn ProviderRegistryFacadeSource,
) -> Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError> {
    source
        .get_snapshot()
        .ok_or_else(|| failed("ProviderRegistryService 尚未 start()"))
}

fn require_effective_provider<'a>(
    snapshot: &'a ProviderRegistryServiceSnapshot,
    provider_id: &str,
) -> Result<&'a ProviderConfigRule, ProviderConfigError> {
    snapshot
        .resolution
        .effective_providers
        .get_rule(provider_id)
        .ok_or_else(|| failed(format!("Provider 不存在: {provider_id}")))
}

fn resolution_input_of(
    provider: &ProviderConfigRule,
    provider_id: &str,
    model_id: &str,
) -> ModelConfigRuleResolutionInput {
    let api = provider.config.api.value_ref();
    ModelConfigRuleResolutionInput {
        provider_id: provider_id.to_string(),
        template_id: provider.template_id.value_ref().cloned(),
        model_id: model_id.to_string(),
        api_type: api
            .and_then(|api| api.type_.value_ref())
            .map(|api_type| api_type.as_str().to_string()),
        base_url: api.and_then(|api| api.base_url.value_ref()).cloned(),
    }
}

fn settings_view_of(
    source: &dyn ProviderRegistryFacadeSource,
) -> Result<ProviderSettingsView, ProviderConfigError> {
    let snapshot = require_snapshot(source)?;
    Ok(create_provider_settings_view(&ProviderSettingsViewInput {
        revision: snapshot.registry.revision,
        zcode_builtin_provider_templates: &snapshot.config.zcode_builtin_provider_templates,
        personal_providers: &snapshot.config.personal_providers,
        personal_models: &snapshot.config.personal_models,
        resolution: &snapshot.resolution,
        account_states: snapshot.account.states.as_ref(),
    }))
}

struct ProviderSettingsViewInput<'a> {
    revision: i64,
    zcode_builtin_provider_templates: &'a ProviderTemplateMap,
    personal_providers: &'a ProviderConfigMap,
    personal_models: &'a ModelConfigRules,
    resolution: &'a ProviderConfigResolution,
    account_states: Option<&'a AccountProviderStates>,
}

fn project_provider(
    input: &ProviderSettingsViewInput<'_>,
    provider: &ResolvedProvider,
) -> ProviderSettingsProviderView {
    let executable = input
        .resolution
        .registry_providers
        .iter()
        .any(|registry| registry.provider_id == provider.provider_id);
    ProviderSettingsProviderView {
        provider_id: provider.provider_id.clone(),
        provider_name: provider.provider_name.clone(),
        template_id: provider.template_id.clone(),
        enabled: provider.enabled,
        account_state: input
            .account_states
            .and_then(|states| states.get(&provider.provider_id))
            .cloned(),
        executable,
        template_config: provider
            .template_config
            .as_ref()
            .map(ProviderConfig::to_json),
        effective_builtin_config: provider
            .effective_builtin_config
            .as_ref()
            .map(ProviderConfig::to_json),
        personal_config: input
            .personal_providers
            .get(&provider.provider_id)
            .map(ProviderConfig::to_json),
        effective_config: provider.config.to_json(),
        issues: provider.provider_issues.clone(),
        models: provider
            .models
            .iter()
            .map(|model| {
                let personal_model_config = input
                    .personal_models
                    .get_exact(&provider.provider_id, &model.model_id);
                let personal_model_rule = input
                    .personal_models
                    .get_exact_rule(&provider.provider_id, &model.model_id);
                ProviderSettingsModelCandidateView {
                    kind: CandidateKind::Candidate,
                    model_id: model.model_id.clone(),
                    builtin: model.source == ResolvedModelSource::Builtin,
                    effective_builtin_config: model.effective_builtin_config.to_json(),
                    personal_exact_config: personal_model_config.as_ref().map(ModelConfig::to_json),
                    use_recommended_config: personal_model_rule.map(|rule| !rule.is_manual()),
                    effective_config: model.config.to_json(),
                    enabled: model.enabled,
                    executable: model.executable,
                    selectable: model.selectable,
                    issues: model.issues.clone(),
                }
            })
            .collect(),
    }
}

fn create_provider_settings_view(input: &ProviderSettingsViewInput<'_>) -> ProviderSettingsView {
    let configured_providers: Vec<&ResolvedProvider> = input
        .resolution
        .resolved_providers
        .iter()
        .filter(|provider| provider.config.visibility != Maybe::Value(ProviderVisibility::Hidden))
        .collect();
    ProviderSettingsView {
        revision: input.revision,
        provider_templates: input
            .zcode_builtin_provider_templates
            .entries()
            .into_iter()
            .map(|(template_id, template)| ProviderSettingsTemplateView {
                template_id,
                template_name_map: template.template_name_map.clone(),
                config: template.config.to_json(),
            })
            .collect(),
        provider_order: configured_providers
            .iter()
            .filter(|provider| {
                provider.config.group == Maybe::Value(ProviderGroup::StandardPersonal)
            })
            .map(|provider| provider.provider_id.clone())
            .collect(),
        providers: configured_providers
            .iter()
            .map(|provider| project_provider(input, provider))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_settings_view_serializes_in_typescript_key_order() {
        let resolution = ProviderConfigResolution {
            effective_builtin_providers: ProviderConfigMap::empty(),
            effective_providers: ProviderConfigMap::empty(),
            resolved_providers: Vec::new(),
            registry_providers: Vec::new(),
            issues: Vec::new(),
        };
        let view = create_provider_settings_view(&ProviderSettingsViewInput {
            revision: 3,
            zcode_builtin_provider_templates: &ProviderTemplateMap::empty(),
            personal_providers: &ProviderConfigMap::empty(),
            personal_models: &ModelConfigRules::empty(),
            resolution: &resolution,
            account_states: None,
        });
        assert_eq!(
            serde_json::to_string(&view).expect("view encodes"),
            r#"{"revision":3,"providerTemplates":[],"providerOrder":[],"providers":[]}"#
        );
    }

    #[test]
    fn selection_view_without_input_has_no_effective_selection_keys() {
        let view = ModelSelectionView {
            revision: 1,
            providers: Vec::new(),
            preferred_selection: None,
            effective_selection: Maybe::Absent,
            selection_issue: None,
        };
        assert_eq!(
            serde_json::to_value(&view).expect("view encodes"),
            json!({"revision": 1, "providers": []})
        );
        let unusable = ModelSelectionView {
            effective_selection: Maybe::Null,
            selection_issue: Some(SelectionIssue::ProviderNotFound),
            ..view
        };
        assert_eq!(
            serde_json::to_string(&unusable).expect("view encodes"),
            r#"{"revision":1,"providers":[],"effectiveSelection":null,"selectionIssue":"provider-not-found"}"#
        );
    }
}
