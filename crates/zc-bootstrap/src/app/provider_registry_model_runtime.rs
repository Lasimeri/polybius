//! Port of `apps/zcode-cli/packages/bootstrap/src/app/provider-registry-model-runtime.ts` (99
//! lines): the model factory over the process provider registry.
//!
//! Differences from the TypeScript:
//! - `ProviderRegistryModelSource` is a trait, implemented here for
//!   [`zc_provider::registry::ProviderRegistry`]; `onDidChange` returns a
//!   [`Subscription`] instead of an unsubscribe closure.
//! - `modelFactory` is the method [`ApiProviderModelRuntime::model_factory`], which returns the
//!   runtime's [`RuntimeModelFactory`] closure over shared state (the TypeScript's arrow field
//!   over `this`).
//! - The model adapter (`Pick<AiSdkModelAdapter, "createModel">`) is the trait
//!   [`ApiProviderModelAdapter`], implemented for [`AiSdkModelAdapter`]; its creation error
//!   becomes a [`RuntimeError`] (a protocol error keeps its name and code).
//! - docs/PORTING.md section 7: the branch that forwards `requestDependencies.requestAuth` for a
//!   `zhipu-account` provider in `off-peak` or `highspeed` mode is not ported; without it no
//!   request auth source is forwarded for any provider.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zc_adapters::model::runner::{
    AiSdkModelAdapter, CreateAiSdkModelError, CreateAiSdkModelOptions,
};
use zc_contracts::model::model::{Model, ModelOptions};
use zc_core::runtime::types::{RuntimeError, RuntimeModelFactory, RuntimeModelFactoryInput};
use zc_provider::registry::{
    ModelSelection, ModelSelectionValidation, ProviderRegistry, ProviderRegistryView,
};
use zc_provider::resolver::{Provider, ProviderModel};
use zc_provider::sources::Subscription;

use super::provider_registry_selection::create_registry_selection_protocol_error;

/// The read side of the provider registry the model factory needs
/// (`ProviderRegistryModelSource`).
pub trait ProviderRegistryModelSource: Send + Sync {
    /// The current view.
    fn get_view(&self) -> Arc<ProviderRegistryView>;
    /// One provider.
    fn get_provider(&self, provider_id: &str) -> Option<Provider>;
    /// One model.
    fn get_model(&self, provider_id: &str, model_id: &str) -> Option<ProviderModel>;
    /// Validates a selection.
    fn validate_selection(&self, selection: &ModelSelection) -> ModelSelectionValidation;
    /// Calls `listener` after every change.
    fn on_did_change(&self, listener: Arc<dyn Fn() + Send + Sync>) -> Subscription;
}

impl ProviderRegistryModelSource for ProviderRegistry {
    fn get_view(&self) -> Arc<ProviderRegistryView> {
        ProviderRegistry::get_view(self)
    }

    fn get_provider(&self, provider_id: &str) -> Option<Provider> {
        ProviderRegistry::get_provider(self, provider_id)
    }

    fn get_model(&self, provider_id: &str, model_id: &str) -> Option<ProviderModel> {
        ProviderRegistry::get_model(self, provider_id, model_id)
    }

    fn validate_selection(&self, selection: &ModelSelection) -> ModelSelectionValidation {
        ProviderRegistry::validate_selection(self, selection)
    }

    fn on_did_change(&self, listener: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        ProviderRegistry::on_did_change(self, Arc::new(move |_event| listener()))
    }
}

/// `Pick<AiSdkModelAdapter, "createModel">`.
pub trait ApiProviderModelAdapter: Send + Sync {
    /// `createModel`.
    fn create_model(
        &self,
        options: CreateAiSdkModelOptions,
    ) -> Result<Arc<dyn Model>, RuntimeError>;
}

impl ApiProviderModelAdapter for AiSdkModelAdapter {
    fn create_model(
        &self,
        options: CreateAiSdkModelOptions,
    ) -> Result<Arc<dyn Model>, RuntimeError> {
        match AiSdkModelAdapter::create_model(self, options) {
            Ok(model) => Ok(Arc::from(model)),
            Err(CreateAiSdkModelError::Protocol(error)) => Err(error.into()),
            Err(error) => Err(RuntimeError::new(error.to_string())),
        }
    }
}

/// The options of [`ApiProviderModelRuntime::new`].
pub struct ApiProviderModelRuntimeOptions {
    /// The registry.
    pub registry: Arc<dyn ProviderRegistryModelSource>,
    /// The model adapter.
    pub model_adapter: Arc<dyn ApiProviderModelAdapter>,
}

struct Inner {
    registry: Arc<dyn ProviderRegistryModelSource>,
    model_adapter: Arc<dyn ApiProviderModelAdapter>,
    started: AtomicBool,
}

/// Looks up the complete facts once in the business registry and creates the model with a
/// frozen static configuration.
pub struct ApiProviderModelRuntime {
    inner: Arc<Inner>,
}

impl ApiProviderModelRuntime {
    /// `new ApiProviderModelRuntime(options)`.
    pub fn new(options: ApiProviderModelRuntimeOptions) -> Self {
        ApiProviderModelRuntime {
            inner: Arc::new(Inner {
                registry: options.registry,
                model_adapter: options.model_adapter,
                started: AtomicBool::new(false),
            }),
        }
    }

    /// `modelFactory`.
    pub fn model_factory(&self) -> RuntimeModelFactory {
        let inner = self.inner.clone();
        Arc::new(move |target: RuntimeModelFactoryInput| inner.model_factory(target))
    }

    /// `start()`.
    pub fn start(&self) {
        self.inner.started.store(true, Ordering::SeqCst);
    }

    /// `dispose()`.
    pub fn dispose(&self) {
        self.inner.started.store(false, Ordering::SeqCst);
    }
}

impl Inner {
    fn model_factory(
        &self,
        target: RuntimeModelFactoryInput,
    ) -> Result<Arc<dyn Model>, RuntimeError> {
        if !self.started.load(Ordering::SeqCst) {
            return Err(RuntimeError::new(
                "ApiProviderModelRuntime \u{5fc5}\u{987b}\u{5148} start() \u{518d}\u{521b}\
                 \u{5efa} Model",
            ));
        }
        let validation = self.registry.validate_selection(&target.selection);
        if !validation.is_ok() {
            return Err(create_registry_selection_protocol_error(&validation).into());
        }
        let provider_id = &target.selection.provider_id;
        let model_id = &target.selection.model_id;
        let Some(provider) = self.registry.get_provider(provider_id) else {
            return Err(RuntimeError::new(
                "Registry Selection \u{6821}\u{9a8c}\u{4e0e} Provider \u{7d22}\u{5f15}\u{7ed3}\
                 \u{679c}\u{4e0d}\u{4e00}\u{81f4}",
            ));
        };
        let Some(registry_model) = self.registry.get_model(provider_id, model_id) else {
            return Err(RuntimeError::new(
                "Registry Selection \u{6821}\u{9a8c}\u{4e0e} Model \u{7d22}\u{5f15}\u{7ed3}\
                 \u{679c}\u{4e0d}\u{4e00}\u{81f4}",
            ));
        };
        self.create_registry_model(&provider, &registry_model, &target)
    }

    /// The output budget belongs to one request and is decided explicitly by the agent
    /// execution chain; the factory never binds it silently. The selection was validated at
    /// the registry boundary above, so the factory repairs no defaults.
    fn create_registry_model(
        &self,
        provider: &Provider,
        registry_model: &ProviderModel,
        target: &RuntimeModelFactoryInput,
    ) -> Result<Arc<dyn Model>, RuntimeError> {
        let normal_reasoning_level = target
            .selection
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.clone());
        // docs/PORTING.md section 7: requestDependencies (off-peak, highspeed) are not ported.
        let _ = &target.request_dependencies;
        self.model_adapter.create_model(CreateAiSdkModelOptions {
            provider_id: provider.provider_id.clone(),
            model_id: registry_model.model_id.clone(),
            provider_config: provider.config.clone(),
            model_config: registry_model.config.clone(),
            display_name: None,
            options: Some(ModelOptions {
                reasoning_level: normal_reasoning_level,
                max_output_tokens: None,
            }),
            request_dependencies: None,
        })
    }
}
