//! Port of `packages/services/src/model-provider/providerFacadeServices.ts` (284 lines): the service
//! of the provider settings and the service of the model selection, each over its facade of
//! crates/zc-provider.
//!
//! NO LISTENER OF THE SETTINGS EVENT CALLS A CHANGE OF ANY PROVIDER, `refresh` OR THE CONNECTIVITY
//! TEST ON THE THREAD THAT CALLS IT: IT WOULD WAIT FOR ITSELF. Two debts of zc-provider are the
//! cause, both read, not probed: `mutate_provider` (facades.rs 848 to 858) holds the provider's lock
//! across the refresh, so a source that reports on the thread of the change calls the listener under
//! that lock; and the registry service calls its listeners on its refresh thread (registry_service.rs
//! 474) behind the release of the waiting change (473), so a listener that asks for a round waits for
//! a round of its own thread. This file cannot enforce it.
//!
//! Every method but `list_remote_models` asks ready first, and a ready that fails calls nothing
//! behind it; the missing connectivity test is told behind ready. Every method that waits takes a
//! cancel token, which the original does not have, and hands it to whatever it calls.
//! `wait_for_provider_operations` takes none (a debt of facades.rs 772 to 775), so the token is looked
//! at directly behind it.
//!
//! Differences of the settings service:
//! - The executor of the remote catalog fails with a cancellation alone, so the row of a list that
//!   throws (`catalog`, mode `throws`) has no counterpart.
//! - The facade is a concrete type here, so the 37 `eligible` rows, whose facade is a double, prove
//!   the judgement as a function over a view and their `calls` are not compared; the 16
//!   `eligible-real` rows go through the real facade.
//!
//! THE SELECTION SERVICE rebuilds its view behind every change of the facade or of the configured
//! default and hands it to its listeners.
//! - THREAD: `model-selection-view`, a named thread of `zc_rt::registry`, one at a time, never the
//!   thread that reports the change. It makes one view for each change that is owed and ends when
//!   none is. The mark that it runs is set under the lock and taken back by a guard, which also
//!   drops what is owed when the thread cannot be started or ends in a way of its own.
//! - LOCK: one, over the revision, the mark of the end, the mark of the thread, the changes owed and
//!   the two subscriptions. NOTHING IS CALLED UNDER IT: not ready, not the default's read, not the
//!   facade, not a listener, not the start of the thread, not the log.
//! - `dispose` fires a token of the service's own that ends the ready and the read of a rebuild. A
//!   caller's `get_view` is not woken by it and fails when its ready or its read returns. `dispose`
//!   waits for no rebuild: one that has begun to call the listeners goes on.
//! - The listeners on the facade and on the default's source hold a `Weak` of the service.
//!
//! Differences of the selection service:
//! - RECORDED DEVIATION: the warning of a failed rebuild names the step and the kind, never the
//!   message, because a message can quote a file where keys lie; the original logs `String(error)`
//!   (rows `ready fails`, `read fails`, `read fails by a schema`). A cancellation is not logged.
//! - A listener that panics, and a panic of ready or of the default's read in a rebuild, is caught
//!   and told by one fixed warning; no further listener gets that view, and the next change goes on.
//! - The listeners are an `Emitter`: a view goes to those that stood when its fire began. The
//!   original walks a live set, so a listener that is removed inside a fire, or a `dispose` inside
//!   it, keeps the view from the later ones there.
//! - Two changes in quick succession can have their first view made between them, with the revision
//!   of the first; the original's one thread makes both views behind both changes.
//! - NOT TESTED: the public constructor's start of the thread by the process's registry and its log
//!   on the process's streams; both are handed in through a private one.
//!
//! No Debug: the two inputs of the connectivity test, which hold a path of the user, and the
//! services.
//!
//! Proven by lanes/t26/provider_facade_services_probe.out (bun).

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard};

use zc_provider::config::model_config::ModelConfigObject;
use zc_provider::config::provider_config::ProviderConfigObject;
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::ProviderOverlayMetadata;
use zc_provider::facades::{
    CreatePersonalProviderViewInput, ModelConfigResolution, ModelSelectionFacade,
    ProviderSettingsCreationResult, ProviderSettingsFacade, ResolveModelConfigInput,
    SavePersonalModelDraftInput,
};
pub use zc_provider::facades::{
    ModelSelectionView, ModelSelectionViewInput, ProviderSettingsProviderView, ProviderSettingsView,
};
use zc_provider::model_listing::{RemoteModelCatalogRequest, RemoteModelCatalogResult};
use zc_provider::registry::ModelSelection;
use zc_provider::sources::Subscription;
use zc_rpc::foundation::{Emitter, Event, IDisposable, to_disposable};
use zc_rt::registry::Registry;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::channels::ServiceChannels;
use zc_shared::model_provider_types::{
    ModelConnectivityError, ModelConnectivityErrorCode, ModelConnectivityResult,
};

use super::remote_model_catalog::RemoteModelCatalogExecutor;
use crate::descriptors::{ServiceDescriptor, create_service_descriptor};
use crate::logger::service_logger::{ServiceLogger, ServiceLoggerOptions, create_service_logger};

/// Waits until the registry behind a facade is ready.
pub type EnsureReady = Arc<dyn Fn(&CancelToken) -> Result<(), ProviderConfigError> + Send + Sync>;

/// The provider settings.
pub trait IProviderSettingsService: Send + Sync {
    /// A change of the settings view. The header says what its listener must not call.
    fn on_did_change(&self) -> Event<ProviderSettingsView>;

    /// The view.
    fn get_view(&self, cancel: &CancelToken) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Reads the sources again.
    fn refresh(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Creates a personal provider.
    fn create_personal_provider(
        &self,
        input: &CreatePersonalProviderViewInput,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsCreationResult, ProviderConfigError>;

    /// The configuration of a saved model or of a draft.
    fn resolve_model_config(
        &self,
        input: &ResolveModelConfigInput,
        cancel: &CancelToken,
    ) -> Result<ModelConfigResolution, ProviderConfigError>;

    /// Saves the personal overlay of a provider.
    fn save_personal_provider_overlay(
        &self,
        provider_id: &str,
        config: &ProviderConfigObject,
        metadata: Option<&ProviderOverlayMetadata>,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Deletes a personal provider.
    fn delete_personal_provider(
        &self,
        provider_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Stores the order of the providers.
    fn reorder_personal_providers(
        &self,
        provider_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Stores the order of a provider's models.
    fn reorder_personal_models(
        &self,
        provider_id: &str,
        model_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Adds a personal model.
    fn add_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        config: &ModelConfigObject,
        use_recommended_config: Option<bool>,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Renames a personal model.
    fn rename_personal_model(
        &self,
        provider_id: &str,
        current_model_id: &str,
        next_model_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Deletes a personal model.
    fn delete_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Saves the model edit dialog.
    fn save_personal_model_draft(
        &self,
        input: &SavePersonalModelDraftInput,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Switches a model on or off.
    fn set_personal_model_enabled(
        &self,
        provider_id: &str,
        model_id: &str,
        enabled: bool,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError>;

    /// Tests a model that is saved and has entered the registry of the target environment.
    fn test_model_connectivity(
        &self,
        input: &ProviderSettingsConnectivityRequest,
        cancel: &CancelToken,
    ) -> Result<ModelConnectivityResult, ProviderConfigError>;

    /// Asks a provider for its models with the connection of a draft. It reads only: nothing is
    /// stored and the registry stays as it is.
    fn list_remote_models(
        &self,
        input: &RemoteModelCatalogRequest,
        cancel: &CancelToken,
    ) -> Result<RemoteModelCatalogResult, ProviderConfigError>;
}

/// The descriptor of [`IProviderSettingsService`].
pub const I_PROVIDER_SETTINGS_SERVICE: ServiceDescriptor<dyn IProviderSettingsService> =
    create_service_descriptor(ServiceChannels::ProviderSettings.as_str());

/// What the connectivity test is given.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderSettingsConnectivityTestInput {
    /// The workspace.
    pub workspace_path: String,
    /// The identity of the workspace; never empty.
    pub workspace_identity: Option<String>,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
}

/// Which model a caller wants tested.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderSettingsConnectivityRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The identity of the workspace; an empty one counts as none.
    pub workspace_identity: Option<String>,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
}

/// Tests the connection of one model.
pub type ProviderSettingsConnectivityTester = Arc<
    dyn Fn(
            &ProviderSettingsConnectivityTestInput,
            &CancelToken,
        ) -> Result<ModelConnectivityResult, ProviderConfigError>
        + Send
        + Sync,
>;

/// The settings service over `facade`. Without `ensure_ready` it is ready at once; without
/// `test_connectivity` or `list_remote_models` the method of that name fails.
pub fn create_provider_settings_service(
    facade: Arc<ProviderSettingsFacade>,
    ensure_ready: Option<EnsureReady>,
    test_connectivity: Option<ProviderSettingsConnectivityTester>,
    list_remote_models: Option<RemoteModelCatalogExecutor>,
) -> Arc<dyn IProviderSettingsService> {
    Arc::new(ProviderSettingsService {
        facade,
        ensure_ready,
        test_connectivity,
        list_remote_models,
    })
}

fn failed<T>(message: &str) -> Result<T, ProviderConfigError> {
    Err(ProviderConfigError::Failed(message.to_owned()))
}

fn wait_until_ready(
    ensure_ready: Option<&EnsureReady>,
    cancel: &CancelToken,
) -> Result<(), ProviderConfigError> {
    match ensure_ready {
        Some(ensure_ready) => ensure_ready(cancel),
        None => Ok(()),
    }
}

/// Why a model cannot be tested. A disabled object still stands in the settings view but does not
/// enter the registry, and what was not published must not be told as a lost configuration. Only the
/// eligibility that the view shows is used: no key is looked up, and the target environment still
/// judges for itself. That a provider is not executable is told only behind the model's own
/// switches.
fn unavailable_code(
    view: &ProviderSettingsView,
    provider_id: &str,
    model_id: &str,
) -> Option<ModelConnectivityErrorCode> {
    let provider = view
        .providers
        .iter()
        .find(|provider| provider.provider_id == provider_id);
    let Some(provider) = provider.filter(|provider| provider.enabled) else {
        return Some(ModelConnectivityErrorCode::ProviderUnavailable);
    };
    let model = provider
        .models
        .iter()
        .find(|model| model.model_id == model_id);
    let Some(model) = model.filter(|model| model.enabled && model.issues.is_empty()) else {
        return Some(ModelConnectivityErrorCode::ModelUnavailable);
    };
    if !provider.executable {
        return Some(ModelConnectivityErrorCode::ProviderUnavailable);
    }
    if !model.executable {
        return Some(ModelConnectivityErrorCode::ModelUnavailable);
    }
    None
}

fn unavailable_result(code: ModelConnectivityErrorCode) -> ModelConnectivityResult {
    let message = match code {
        ModelConnectivityErrorCode::ProviderUnavailable => {
            "This provider is currently unavailable for connectivity testing."
        }
        ModelConnectivityErrorCode::ModelUnavailable => {
            "This model is currently unavailable for connectivity testing."
        }
    };
    ModelConnectivityResult::Failure {
        error: ModelConnectivityError {
            message: message.to_owned(),
            code: Some(code),
        },
    }
}

struct ProviderSettingsService {
    facade: Arc<ProviderSettingsFacade>,
    ensure_ready: Option<EnsureReady>,
    test_connectivity: Option<ProviderSettingsConnectivityTester>,
    list_remote_models: Option<RemoteModelCatalogExecutor>,
}

impl ProviderSettingsService {
    fn ready(&self, cancel: &CancelToken) -> Result<(), ProviderConfigError> {
        wait_until_ready(self.ensure_ready.as_ref(), cancel)
    }
}

impl IProviderSettingsService for ProviderSettingsService {
    fn on_did_change(&self) -> Event<ProviderSettingsView> {
        let facade = self.facade.clone();
        Event::new(move |listener| {
            let subscription = facade.on_did_change(listener);
            to_disposable(move || subscription.unsubscribe())
        })
    }

    fn get_view(&self, cancel: &CancelToken) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.get_view()
    }

    fn refresh(
        &self,
        reason: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.refresh(reason, cancel)
    }

    fn create_personal_provider(
        &self,
        input: &CreatePersonalProviderViewInput,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsCreationResult, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.create_personal_provider(input, cancel)
    }

    fn resolve_model_config(
        &self,
        input: &ResolveModelConfigInput,
        cancel: &CancelToken,
    ) -> Result<ModelConfigResolution, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.resolve_model_config(input)
    }

    fn save_personal_provider_overlay(
        &self,
        provider_id: &str,
        config: &ProviderConfigObject,
        metadata: Option<&ProviderOverlayMetadata>,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade
            .save_personal_provider_overlay(provider_id, config, metadata, cancel)
    }

    fn delete_personal_provider(
        &self,
        provider_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.delete_personal_provider(provider_id, cancel)
    }

    fn reorder_personal_providers(
        &self,
        provider_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.reorder_personal_providers(provider_ids, cancel)
    }

    fn reorder_personal_models(
        &self,
        provider_id: &str,
        model_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade
            .reorder_personal_models(provider_id, model_ids, cancel)
    }

    fn add_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        config: &ModelConfigObject,
        use_recommended_config: Option<bool>,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.add_personal_model(
            provider_id,
            model_id,
            config,
            use_recommended_config,
            cancel,
        )
    }

    fn rename_personal_model(
        &self,
        provider_id: &str,
        current_model_id: &str,
        next_model_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade
            .rename_personal_model(provider_id, current_model_id, next_model_id, cancel)
    }

    fn delete_personal_model(
        &self,
        provider_id: &str,
        model_id: &str,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade
            .delete_personal_model(provider_id, model_id, cancel)
    }

    fn save_personal_model_draft(
        &self,
        input: &SavePersonalModelDraftInput,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade.save_personal_model_draft(input, cancel)
    }

    fn set_personal_model_enabled(
        &self,
        provider_id: &str,
        model_id: &str,
        enabled: bool,
        cancel: &CancelToken,
    ) -> Result<ProviderSettingsView, ProviderConfigError> {
        self.ready(cancel)?;
        self.facade
            .set_personal_model_enabled(provider_id, model_id, enabled, cancel)
    }

    fn test_model_connectivity(
        &self,
        input: &ProviderSettingsConnectivityRequest,
        cancel: &CancelToken,
    ) -> Result<ModelConnectivityResult, ProviderConfigError> {
        self.ready(cancel)?;
        let Some(test_connectivity) = &self.test_connectivity else {
            // Line 177: the environment has no connectivity test.
            return failed(
                "\u{5f53}\u{524d} Environment \u{672a}\u{88c5}\u{914d}\u{6a21}\u{578b}\u{8fde}\u{901a}\u{6027}\u{6d4b}\u{8bd5}\u{80fd}\u{529b}",
            );
        };
        self.facade.wait_for_provider_operations(&input.provider_id);
        cancel.check()?;
        let view = self.facade.get_view()?;
        if let Some(code) = unavailable_code(&view, &input.provider_id, &input.model_id) {
            return Ok(unavailable_result(code));
        }
        let given = ProviderSettingsConnectivityTestInput {
            workspace_path: input.workspace_path.clone(),
            workspace_identity: input
                .workspace_identity
                .clone()
                .filter(|identity| !identity.is_empty()),
            provider_id: input.provider_id.clone(),
            model_id: input.model_id.clone(),
        };
        test_connectivity(&given, cancel)
    }

    fn list_remote_models(
        &self,
        input: &RemoteModelCatalogRequest,
        cancel: &CancelToken,
    ) -> Result<RemoteModelCatalogResult, ProviderConfigError> {
        // The draft of a form has nothing to do with the registry or with what is saved, so neither
        // ready nor the eligibility of the snapshot is asked.
        let Some(list_remote_models) = &self.list_remote_models else {
            // Line 218: the environment has no detection of models.
            return failed(
                "\u{5f53}\u{524d} Environment \u{672a}\u{88c5}\u{914d}\u{6a21}\u{578b}\u{53ef}\u{7528}\u{6027}\u{63a2}\u{6d4b}\u{80fd}\u{529b}",
            );
        };
        list_remote_models(input, cancel).map_err(ProviderConfigError::Cancelled)
    }
}

/// The models that can be selected.
pub trait IModelSelectionService: Send + Sync {
    /// A change of the selection view, called on the service's own thread.
    fn on_did_change(&self) -> Event<ModelSelectionView>;

    /// The view for `input`, which concerns this caller alone.
    fn get_view(
        &self,
        input: Option<&ModelSelectionViewInput>,
        cancel: &CancelToken,
    ) -> Result<ModelSelectionView, ProviderConfigError>;
}

/// The descriptor of [`IModelSelectionService`].
pub const I_MODEL_SELECTION_SERVICE: ServiceDescriptor<dyn IModelSelectionService> =
    create_service_descriptor(ServiceChannels::ModelSelection.as_str());

/// Where the configured default selection is read.
pub trait ModelSelectionConfiguredDefaultSource: Send + Sync {
    /// The configured default, if there is one.
    fn read(&self, cancel: &CancelToken) -> Result<Option<ModelSelection>, ProviderConfigError>;

    /// Calls `listener` after every change. None: this source does not report its changes.
    fn on_did_change(&self, _listener: Arc<dyn Fn() + Send + Sync>) -> Option<Subscription> {
        None
    }
}

/// The selection service over `facade`. Without `ensure_ready` it is ready at once. Its owner calls
/// `dispose`.
pub fn create_model_selection_service(
    facade: Arc<ModelSelectionFacade>,
    ensure_ready: Option<EnsureReady>,
    configured_default_source: Option<Arc<dyn ModelSelectionConfiguredDefaultSource>>,
) -> Arc<ModelSelectionService> {
    ModelSelectionService::new(
        facade,
        ensure_ready,
        configured_default_source,
        Box::new(|work| {
            Registry::global()
                .try_spawn("model-selection-view", work)
                .is_ok()
        }),
        ServiceLoggerOptions::default(),
    )
}

/// What every warning of a rebuild begins with (line 256: "ModelSelection View refresh failed").
const REFRESH_FAILED: &str = "ModelSelection View \u{5237}\u{65b0}\u{5931}\u{8d25}";

/// Starts a thread that runs the work and answers whether it did. Where it did not, the work is
/// dropped.
type StartThread = Box<dyn Fn(Box<dyn FnOnce() + Send>) -> bool + Send + Sync>;

/// What a rebuild is at.
#[derive(Clone, Copy)]
enum Step {
    Ready,
    ConfiguredDefault,
    View,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Ready => "ready",
            Step::ConfiguredDefault => "the configured default",
            Step::View => "the view",
        }
    }
}

struct SelectionState {
    revision: i64,
    disposed: bool,
    /// The thread runs or is being started.
    running: bool,
    /// The changes whose view has not been begun.
    owed: usize,
    subscriptions: Vec<Subscription>,
}

struct SelectionCore {
    facade: Arc<ModelSelectionFacade>,
    ensure_ready: Option<EnsureReady>,
    configured_default_source: Option<Arc<dyn ModelSelectionConfiguredDefaultSource>>,
    start_thread: StartThread,
    log: ServiceLogger,
    changes: Emitter<ModelSelectionView>,
    /// Fired by `dispose`; a rebuild waits with it.
    ended: CancelToken,
    state: Mutex<SelectionState>,
}

impl SelectionCore {
    fn state(&self) -> MutexGuard<'_, SelectionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn check_alive(&self) -> Result<(), ProviderConfigError> {
        let disposed = self.state().disposed;
        if disposed {
            // Lines 236 and 238: the service is disposed.
            return failed("ModelSelectionService \u{5df2} dispose");
        }
        Ok(())
    }

    /// The view; `at` holds the step that was reached.
    fn view(
        &self,
        input: Option<&ModelSelectionViewInput>,
        cancel: &CancelToken,
        at: &Cell<Step>,
    ) -> Result<ModelSelectionView, ProviderConfigError> {
        at.set(Step::Ready);
        wait_until_ready(self.ensure_ready.as_ref(), cancel)?;
        self.check_alive()?;
        at.set(Step::ConfiguredDefault);
        let configured_default = match &self.configured_default_source {
            Some(source) => source.read(cancel)?,
            None => None,
        };
        self.check_alive()?;
        at.set(Step::View);
        let base = self
            .facade
            .get_view(configured_default.as_ref(), None, None)?;
        let revision = self.raise_revision_to(base.revision);
        self.facade
            .get_view(configured_default.as_ref(), Some(revision), input)
    }

    fn raise_revision_to(&self, base: i64) -> i64 {
        let mut state = self.state();
        state.revision = state.revision.max(base);
        state.revision
    }

    /// A change: the revision goes up on the thread that reports it, the view is made on another.
    fn report_change(self: &Arc<Self>) {
        {
            let mut state = self.state();
            if state.disposed {
                return;
            }
            state.revision += 1;
            state.owed += 1;
            if state.running {
                return;
            }
            state.running = true;
        }
        let turn = RebuildTurn {
            core: self.clone(),
            holds_the_mark: true,
        };
        if !(self.start_thread)(Box::new(move || turn.run())) {
            self.warn(&format!(
                "{REFRESH_FAILED}: its thread could not be started"
            ));
        }
    }

    /// Makes the view of one change and hands it to the listeners. Behind a dispose it says nothing.
    fn rebuild(&self) {
        let at = Cell::new(Step::Ready);
        let outcome = catch_unwind(AssertUnwindSafe(|| self.view(None, &self.ended, &at)));
        if self.check_alive().is_err() {
            return;
        }
        let kind = match outcome {
            Ok(Ok(view)) => {
                if catch_unwind(AssertUnwindSafe(|| self.changes.fire(&view))).is_err() {
                    self.warn("ModelSelection View: a listener failed");
                }
                return;
            }
            Ok(Err(ProviderConfigError::Cancelled(_))) => return,
            Ok(Err(ProviderConfigError::Schema(error))) => {
                format!("a schema error with {} issues", error.issues.len())
            }
            Ok(Err(ProviderConfigError::Failed(_))) => "an error".to_owned(),
            Err(_) => "a panic".to_owned(),
        };
        self.warn(&format!("{REFRESH_FAILED}: {}: {kind}", at.get().name()));
    }

    fn warn(&self, message: &str) {
        self.log.warn(None, &[message]);
    }
}

/// The mark that the thread runs. Whoever holds it takes it back, on every way out.
struct RebuildTurn {
    core: Arc<SelectionCore>,
    holds_the_mark: bool,
}

impl RebuildTurn {
    fn run(mut self) {
        while self.take_change() {
            self.core.rebuild();
        }
    }

    /// Takes one change that is owed. Where there is none the mark goes back in the same step, so
    /// that a change reported behind it starts a thread of its own.
    fn take_change(&mut self) -> bool {
        let mut state = self.core.state();
        if state.owed > 0 && !state.disposed {
            state.owed -= 1;
            return true;
        }
        state.owed = 0;
        state.running = false;
        self.holds_the_mark = false;
        false
    }
}

impl Drop for RebuildTurn {
    fn drop(&mut self) {
        if self.holds_the_mark {
            let mut state = self.core.state();
            state.owed = 0;
            state.running = false;
        }
    }
}

/// The service that [`create_model_selection_service`] makes.
pub struct ModelSelectionService {
    core: Arc<SelectionCore>,
}

impl ModelSelectionService {
    fn new(
        facade: Arc<ModelSelectionFacade>,
        ensure_ready: Option<EnsureReady>,
        configured_default_source: Option<Arc<dyn ModelSelectionConfiguredDefaultSource>>,
        start_thread: StartThread,
        log: ServiceLoggerOptions,
    ) -> Arc<Self> {
        let core = Arc::new(SelectionCore {
            facade,
            ensure_ready,
            configured_default_source,
            start_thread,
            log: create_service_logger("model-selection", log),
            changes: Emitter::new(),
            ended: CancelToken::new(),
            state: Mutex::new(SelectionState {
                revision: 0,
                disposed: false,
                running: false,
                owed: 0,
                subscriptions: Vec::new(),
            }),
        });
        let owner = Arc::downgrade(&core);
        let on_facade = core
            .facade
            .on_did_change(Arc::new(move |_view: &ModelSelectionView| {
                if let Some(core) = owner.upgrade() {
                    core.report_change();
                }
            }));
        let owner = Arc::downgrade(&core);
        let on_default = core.configured_default_source.as_ref().and_then(|source| {
            source.on_did_change(Arc::new(move || {
                if let Some(core) = owner.upgrade() {
                    core.report_change();
                }
            }))
        });
        core.state().subscriptions = std::iter::once(on_facade).chain(on_default).collect();
        Arc::new(ModelSelectionService { core })
    }
}

impl IModelSelectionService for ModelSelectionService {
    fn on_did_change(&self) -> Event<ModelSelectionView> {
        self.core.changes.event()
    }

    fn get_view(
        &self,
        input: Option<&ModelSelectionViewInput>,
        cancel: &CancelToken,
    ) -> Result<ModelSelectionView, ProviderConfigError> {
        self.core.view(input, cancel, &Cell::new(Step::Ready))
    }
}

impl IDisposable for ModelSelectionService {
    fn dispose(&self) {
        let subscriptions = {
            let mut state = self.core.state();
            if state.disposed {
                return;
            }
            state.disposed = true;
            std::mem::take(&mut state.subscriptions)
        };
        for subscription in subscriptions {
            subscription.unsubscribe();
        }
        self.core.changes.dispose();
        self.core.ended.cancel(CancelReason::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, OnceLock};
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_provider::config::provider_config::{
        ProviderConfig, ProviderConfigMap, ProviderTemplateMap,
    };
    use zc_provider::config::schema::{
        parse_personal_model_config_rules, parse_personal_provider_config_map,
        parse_provider_config, parse_zcode_builtin_model_config_rules,
    };
    use zc_provider::config_service::{
        CreatePersonalProviderInput, PersonalModelDraft, PersonalProviderCreation,
        ProviderModelMembership,
    };
    use zc_provider::facades::{ProviderRegistryFacadeSource, ProviderSettingsMutationTarget};
    use zc_provider::registry::ProviderRegistryView;
    use zc_provider::registry_service::{
        ProviderRegistryService, ProviderRegistryServiceChangedEvent,
        ProviderRegistryServiceDependencies, ProviderRegistryServiceSnapshot,
    };
    use zc_provider::sources::{
        AccountProviderConfigSnapshot, ChangeListener, ProviderConfigSnapshot, ProviderSource,
        Subscription,
    };
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/provider_facade_services_probe.out");

    type Failure = ProviderConfigError;
    type Snapshot = Arc<ProviderRegistryServiceSnapshot>;
    type ChangeListeners = Vec<(
        u64,
        Arc<dyn Fn(&ProviderRegistryServiceChangedEvent) + Send + Sync>,
    )>;

    fn rows(kind: &str) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect();
        assert!(!rows.is_empty(), "no row of the kind {kind}");
        rows
    }

    fn text<'a>(value: &'a Value, name: &str) -> &'a str {
        value[name].as_str().expect("a text")
    }

    fn broken<T>(message: &str) -> Result<T, Failure> {
        Err(ProviderConfigError::Failed(message.to_owned()))
    }

    #[derive(Clone, Default)]
    struct Calls(Arc<Mutex<Vec<String>>>);

    impl Calls {
        fn push(&self, call: impl Into<String>) {
            self.0.lock().unwrap().push(call.into());
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    struct Fixed<T>(T);

    impl<T: Clone + Send + Sync> ProviderSource<T> for Fixed<T> {
        fn read(&self, _cancel: &CancelToken) -> Result<T, Failure> {
            Ok(self.0.clone())
        }

        fn on_did_change(&self, _listener: ChangeListener) -> Subscription {
            Subscription::noop()
        }
    }

    /// The snapshot of the real registry service over the record's configuration.
    fn real_snapshot() -> Snapshot {
        static SNAPSHOT: OnceLock<Snapshot> = OnceLock::new();
        SNAPSHOT
            .get_or_init(|| {
                let meta = rows("meta").remove(0);
                let input = &meta["input"];
                let registry = ProviderRegistryService::new(ProviderRegistryServiceDependencies {
                    config_source: Arc::new(Fixed(Arc::new(ProviderConfigSnapshot {
                        revision: "config-1".into(),
                        zcode_builtin_revision: "builtin-1".into(),
                        personal_revision: "personal-1".into(),
                        zcode_builtin_providers: ProviderConfigMap::empty(),
                        zcode_builtin_provider_templates: ProviderTemplateMap::empty(),
                        personal_providers: parse_personal_provider_config_map(
                            &input["personalProviders"],
                        )
                        .expect("the providers of the record"),
                        zcode_builtin_model_rules: parse_zcode_builtin_model_config_rules(
                            &input["builtinModelRules"],
                        )
                        .expect("the rules of the record"),
                        personal_models: parse_personal_model_config_rules(
                            &input["personalModelRules"],
                        )
                        .expect("the personal rules of the record"),
                        personal_provider_order: None,
                    }))),
                    account_source: Arc::new(Fixed(Arc::new(AccountProviderConfigSnapshot {
                        revision: "account-1".into(),
                        based_on_zcode_builtin_revision: "builtin-1".into(),
                        providers: ProviderConfigMap::empty(),
                        states: Some(Default::default()),
                    }))),
                    resolver: None,
                });
                registry
                    .start(&CancelToken::new())
                    .expect("the registry starts");
                let snapshot = registry.get_snapshot().expect("a snapshot");
                registry.dispose();
                snapshot
            })
            .clone()
    }

    fn snapshot_at(revision: i64) -> Snapshot {
        let mut snapshot = (*real_snapshot()).clone();
        snapshot.registry = Arc::new(ProviderRegistryView {
            revision,
            ..(*snapshot.registry).clone()
        });
        Arc::new(snapshot)
    }

    /// The real snapshot at a revision that the case decides, with changes that it reports.
    struct Source {
        calls: Calls,
        snapshot: Mutex<Snapshot>,
        listeners: Arc<Mutex<ChangeListeners>>,
        next: Mutex<u64>,
    }

    impl Source {
        fn new(calls: &Calls) -> Arc<Self> {
            Arc::new(Source {
                calls: calls.clone(),
                snapshot: Mutex::new(snapshot_at(1)),
                listeners: Arc::default(),
                next: Mutex::new(0),
            })
        }

        fn publish(&self, revision: Option<i64>) {
            if let Some(revision) = revision {
                *self.snapshot.lock().unwrap() = snapshot_at(revision);
            }
            let event = ProviderRegistryServiceChangedEvent {
                snapshot: self.snapshot.lock().unwrap().clone(),
                reasons: vec!["case".into()],
            };
            let listeners: Vec<_> = self
                .listeners
                .lock()
                .unwrap()
                .iter()
                .map(|(_, listener)| listener.clone())
                .collect();
            for listener in listeners {
                listener(&event);
            }
        }

        fn listening(&self) -> usize {
            self.listeners.lock().unwrap().len()
        }
    }

    impl ProviderRegistryFacadeSource for Source {
        fn get_snapshot(&self) -> Option<Snapshot> {
            Some(self.snapshot.lock().unwrap().clone())
        }

        fn get_view(&self) -> Arc<ProviderRegistryView> {
            self.snapshot.lock().unwrap().registry.clone()
        }

        fn refresh(&self, reason: &str, _cancel: &CancelToken) -> Result<Snapshot, Failure> {
            self.calls.push(format!("source.refresh {reason}"));
            Ok(self.snapshot.lock().unwrap().clone())
        }

        fn on_did_change(
            &self,
            listener: Arc<dyn Fn(&ProviderRegistryServiceChangedEvent) + Send + Sync>,
        ) -> Subscription {
            let id = {
                let mut next = self.next.lock().unwrap();
                *next += 1;
                *next
            };
            self.listeners.lock().unwrap().push((id, listener));
            let listeners = self.listeners.clone();
            Subscription::new(move || listeners.lock().unwrap().retain(|(one, _)| *one != id))
        }
    }

    /// The write target: a call is its name and its texts, switches and lists.
    struct Target {
        calls: Calls,
        fails: bool,
        sources: bool,
    }

    impl Target {
        fn call(&self, name: &str, plain: &[Value]) -> Result<(), Failure> {
            let mut call = format!("target.{name}");
            for one in plain {
                call.push(' ');
                call.push_str(&one.to_string());
            }
            self.calls.push(call);
            if self.fails {
                return broken("the target fails");
            }
            Ok(())
        }
    }

    type Membership<'a> = Option<&'a ProviderModelMembership>;

    impl ProviderSettingsMutationTarget for Target {
        fn create_personal_provider(
            &self,
            _input: &CreatePersonalProviderInput,
            _cancel: &CancelToken,
        ) -> Result<PersonalProviderCreation, Failure> {
            self.call("createPersonalProvider", &[])?;
            Ok(PersonalProviderCreation {
                provider_id: "created".into(),
            })
        }

        fn save_personal_provider_overlay(
            &self,
            provider_id: &str,
            _config: &ProviderConfig,
            _membership: Membership<'_>,
            metadata: Option<&ProviderOverlayMetadata>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            assert_eq!(metadata.and_then(|given| given.enabled), Some(false));
            self.call("savePersonalProviderOverlay", &[json!(provider_id)])
        }

        fn delete_personal_provider(
            &self,
            provider_id: &str,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call("deletePersonalProvider", &[json!(provider_id)])
        }

        fn reorder_personal_providers(
            &self,
            provider_ids: &[String],
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call("reorderPersonalProviders", &[json!(provider_ids)])
        }

        fn reorder_personal_models(
            &self,
            provider_id: &str,
            model_ids: &[String],
            _membership: Membership<'_>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call(
                "reorderPersonalModels",
                &[json!(provider_id), json!(model_ids)],
            )
        }

        fn add_personal_model(
            &self,
            provider_id: &str,
            model_id: &str,
            _config: &zc_provider::config::model_config::ModelConfig,
            _membership: Membership<'_>,
            use_recommended_config: Option<bool>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call(
                "addPersonalModel",
                &[
                    json!(provider_id),
                    json!(model_id),
                    json!(use_recommended_config),
                ],
            )
        }

        fn rename_personal_model(
            &self,
            provider_id: &str,
            current_model_id: &str,
            next_model_id: &str,
            _membership: Membership<'_>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call(
                "renamePersonalModel",
                &[
                    json!(provider_id),
                    json!(current_model_id),
                    json!(next_model_id),
                ],
            )
        }

        fn delete_personal_model(
            &self,
            provider_id: &str,
            model_id: &str,
            _membership: Membership<'_>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call(
                "deletePersonalModel",
                &[json!(provider_id), json!(model_id)],
            )
        }

        fn save_personal_model_draft(
            &self,
            draft: &PersonalModelDraft,
            _membership: Membership<'_>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call(
                "savePersonalModelDraft",
                &[
                    json!(draft.provider_id),
                    json!(draft.original_model_id),
                    json!(draft.next_model_id),
                    json!(draft.expected_personal_revision),
                    json!(draft.use_recommended_config),
                ],
            )
        }

        fn set_personal_model_enabled(
            &self,
            provider_id: &str,
            model_id: &str,
            enabled: bool,
            _membership: Membership<'_>,
            _cancel: &CancelToken,
        ) -> Result<(), Failure> {
            self.call(
                "setPersonalModelEnabled",
                &[json!(provider_id), json!(model_id), json!(enabled)],
            )
        }

        fn refresh(&self, reason: &str, _cancel: &CancelToken) -> Result<Snapshot, Failure> {
            self.calls.push(format!("target.refresh {reason}"));
            Ok(real_snapshot())
        }

        fn refresh_sources(
            &self,
            reason: &str,
            _cancel: &CancelToken,
        ) -> Option<Result<Snapshot, Failure>> {
            if !self.sources {
                return None;
            }
            self.calls.push(format!("target.refreshSources {reason}"));
            Some(Ok(real_snapshot()))
        }
    }

    fn ready_double(calls: &Calls, fails: bool) -> EnsureReady {
        let calls = calls.clone();
        Arc::new(move |_cancel| {
            calls.push("ready");
            if fails { broken("not ready") } else { Ok(()) }
        })
    }

    fn shown<T: serde::Serialize>(result: Result<T, Failure>) -> Value {
        match result {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": error.to_string() }),
        }
    }

    fn view_shown(view: &ProviderSettingsView) -> Value {
        json!({ "revision": view.revision, "providerOrder": view.provider_order })
    }

    fn model_config(value: &Value) -> ModelConfigObject {
        serde_json::from_value(value.clone()).expect("a model's configuration")
    }

    fn ids(value: &Value) -> Vec<String> {
        serde_json::from_value(value.clone()).expect("a list of ids")
    }

    /// Calls the method of a `forward` row and shows its answer as the record does.
    fn play(
        service: &dyn IProviderSettingsService,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Failure> {
        let cancel = &CancelToken::new();
        let id = |at: usize| args[at].as_str().expect("an id");
        let view = match method {
            "getView" => service.get_view(cancel),
            "refresh" => service.refresh(id(0), cancel),
            "createPersonalProvider" => {
                let created = service.create_personal_provider(
                    &CreatePersonalProviderViewInput {
                        provider_name: Some(text(&args[0], "providerName").to_owned()),
                        ..Default::default()
                    },
                    cancel,
                )?;
                let mut value = view_shown(&created.view);
                value["providerId"] = json!(created.provider_id);
                return Ok(value);
            }
            "resolveModelConfig" => {
                let resolution = service.resolve_model_config(
                    &ResolveModelConfigInput::Saved {
                        provider_id: text(&args[0], "providerId").to_owned(),
                        model_id: text(&args[0], "modelId").to_owned(),
                    },
                    cancel,
                )?;
                let config = serde_json::to_value(&resolution.effective_config).expect("JSON");
                return Ok(json!({
                    "issues": resolution.issues.len(), "enabled": config["enabled"],
                }));
            }
            "savePersonalProviderOverlay" => service.save_personal_provider_overlay(
                id(0),
                &serde_json::from_value(args[1].clone()).expect("a provider's configuration"),
                Some(&ProviderOverlayMetadata {
                    enabled: args[2]["enabled"].as_bool(),
                    ..Default::default()
                }),
                cancel,
            ),
            "deletePersonalProvider" => service.delete_personal_provider(id(0), cancel),
            "reorderPersonalProviders" => {
                service.reorder_personal_providers(&ids(&args[0]), cancel)
            }
            "reorderPersonalModels" => {
                service.reorder_personal_models(id(0), &ids(&args[1]), cancel)
            }
            "addPersonalModel" => service.add_personal_model(
                id(0),
                id(1),
                &model_config(&args[2]),
                args[3].as_bool(),
                cancel,
            ),
            "renamePersonalModel" => service.rename_personal_model(id(0), id(1), id(2), cancel),
            "deletePersonalModel" => service.delete_personal_model(id(0), id(1), cancel),
            "savePersonalModelDraft" => service.save_personal_model_draft(
                &SavePersonalModelDraftInput {
                    provider_id: text(&args[0], "providerId").to_owned(),
                    original_model_id: text(&args[0], "originalModelId").to_owned(),
                    next_model_id: text(&args[0], "nextModelId").to_owned(),
                    personal_config: model_config(&args[0]["personalConfig"]),
                    use_recommended_config: args[0]["useRecommendedConfig"].as_bool(),
                    based_on_revision: args[0]["basedOnRevision"].as_i64().expect("a revision"),
                },
                cancel,
            ),
            "setPersonalModelEnabled" => service.set_personal_model_enabled(
                id(0),
                id(1),
                args[2].as_bool().expect("a switch"),
                cancel,
            ),
            other => panic!("the record names an unknown method {other}"),
        };
        view.map(|view| view_shown(&view))
    }

    #[test]
    fn every_method_asks_ready_first_and_forwards() {
        let mut wrong = Vec::new();
        for row in rows("forward") {
            let (method, mode) = (text(&row, "method"), text(&row, "mode"));
            let calls = Calls::default();
            let target = (mode != "no-target").then(|| {
                Arc::new(Target {
                    calls: calls.clone(),
                    fails: mode == "target-fails",
                    sources: mode == "sources",
                }) as Arc<dyn ProviderSettingsMutationTarget>
            });
            let service = create_provider_settings_service(
                Arc::new(ProviderSettingsFacade::new(Source::new(&calls), target)),
                Some(ready_double(&calls, mode == "ready-fails")),
                None,
                None,
            );
            let args = row["args"].as_array().expect("arguments");
            let result = shown(play(service.as_ref(), method, args));
            if result != row["result"] || json!(calls.take()) != row["calls"] {
                wrong.push(format!("{method} in the mode {mode}"));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn the_event_is_the_facades_until_its_handle_is_disposed() {
        let row = rows("event").remove(0);
        let calls = Calls::default();
        let source = Source::new(&calls);
        let service = create_provider_settings_service(
            Arc::new(ProviderSettingsFacade::new(source.clone(), None)),
            Some(ready_double(&calls, false)),
            None,
            None,
        );
        let heard = Arc::new(Mutex::new(0_u64));
        let counted = heard.clone();
        let handle = service.on_did_change().listen(move |_view| {
            *counted.lock().unwrap() += 1;
        });
        let during = source.listening();
        source.publish(None);
        source.publish(None);
        let before = *heard.lock().unwrap();
        handle.dispose();
        source.publish(None);
        let after = *heard.lock().unwrap();
        assert_eq!(
            json!({
                "kind": "event", "during": during, "before": before, "after": after,
                "left": source.listening(), "calls": calls.take(),
            }),
            row
        );
    }

    /// The facade of these rows is a double and a concrete type here, so the judgement is asked as
    /// a function over a view and the rows' `calls` are not compared.
    #[test]
    fn what_keeps_a_model_from_the_test_is_judged_in_the_originals_order() {
        let mut wrong = Vec::new();
        for (at, row) in rows("eligible").into_iter().enumerate() {
            let mut providers = Vec::new();
            if row["provider"].is_object() {
                let mut models = Vec::new();
                if row["model"].is_object() {
                    models.push(json!({
                        "kind": "candidate", "modelId": "m", "builtin": false,
                        "effectiveBuiltinConfig": {}, "effectiveConfig": {}, "selectable": false,
                        "enabled": row["model"]["enabled"],
                        "executable": row["model"]["executable"],
                        "issues": row["model"]["issues"],
                    }));
                }
                providers.push(json!({
                    "providerId": "p", "effectiveConfig": {}, "issues": [], "models": models,
                    "enabled": row["provider"]["enabled"],
                    "executable": row["provider"]["executable"],
                }));
            }
            let view: ProviderSettingsView = serde_json::from_value(json!({
                "revision": 1, "providerTemplates": [], "providerOrder": [], "providers": providers,
            }))
            .expect("a view");
            let result = match unavailable_code(&view, "p", "m") {
                Some(code) => unavailable_result(code),
                None => ModelConnectivityResult::Success,
            };
            if serde_json::to_value(&result).expect("JSON") != row["result"] {
                wrong.push(at);
            }
        }
        assert_eq!(wrong, Vec::<usize>::new());
    }

    #[test]
    fn a_model_of_the_real_facade_is_judged_as_the_originals() {
        let mut wrong = Vec::new();
        for row in rows("eligible-real") {
            let (provider_id, model_id) = (text(&row, "providerId"), text(&row, "modelId"));
            let service = create_provider_settings_service(
                Arc::new(ProviderSettingsFacade::new(
                    Source::new(&Calls::default()),
                    None,
                )),
                None,
                Some(Arc::new(|_given, _cancel| {
                    Ok(ModelConnectivityResult::Success)
                })),
                None,
            );
            let result = service.test_model_connectivity(
                &ProviderSettingsConnectivityRequest {
                    workspace_path: "/w".into(),
                    workspace_identity: None,
                    provider_id: provider_id.into(),
                    model_id: model_id.into(),
                },
                &CancelToken::new(),
            );
            if shown(result) != json!({ "value": row["result"] }) {
                wrong.push(format!("{provider_id} {model_id}"));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn the_connectivity_test_is_given_what_the_original_gives_it() {
        let mut wrong = Vec::new();
        for row in rows("tester") {
            let (name, mode) = (text(&row, "name"), text(&row, "mode").to_owned());
            let calls = Calls::default();
            let given = Arc::new(Mutex::new(Vec::new()));
            let tester: ProviderSettingsConnectivityTester = {
                let (calls, given, mode) = (calls.clone(), given.clone(), mode.clone());
                Arc::new(move |input, _cancel| {
                    calls.push("test");
                    let mut shown = json!({
                        "workspacePath": input.workspace_path, "providerId": input.provider_id,
                        "modelId": input.model_id,
                    });
                    if let Some(identity) = &input.workspace_identity {
                        shown["workspaceIdentity"] = json!(identity);
                    }
                    given.lock().unwrap().push(shown);
                    match mode.as_str() {
                        "throws" => broken("the test breaks"),
                        "failure" => Ok(ModelConnectivityResult::Failure {
                            error: ModelConnectivityError {
                                message: "refused".into(),
                                code: None,
                            },
                        }),
                        _ => Ok(ModelConnectivityResult::Success),
                    }
                })
            };
            let service = create_provider_settings_service(
                Arc::new(ProviderSettingsFacade::new(Source::new(&calls), None)),
                Some(ready_double(&calls, mode.ends_with("not-ready"))),
                (!mode.starts_with("absent")).then_some(tester),
                None,
            );
            let request = &row["request"];
            let result = service.test_model_connectivity(
                &ProviderSettingsConnectivityRequest {
                    workspace_path: text(request, "workspacePath").into(),
                    workspace_identity: request["workspaceIdentity"].as_str().map(str::to_owned),
                    provider_id: text(request, "providerId").into(),
                    model_id: text(request, "modelId").into(),
                },
                &CancelToken::new(),
            );
            if shown(result) != row["result"]
                || json!(calls.take()) != row["calls"]
                || json!(*given.lock().unwrap()) != row["given"]
            {
                wrong.push(name.to_owned());
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn a_token_that_fired_meanwhile_ends_the_connectivity_test_before_it_starts() {
        let calls = Calls::default();
        let tested = calls.clone();
        let service = create_provider_settings_service(
            Arc::new(ProviderSettingsFacade::new(Source::new(&calls), None)),
            Some(Arc::new(|cancel: &CancelToken| {
                cancel.cancel(CancelReason::User);
                Ok(())
            })),
            Some(Arc::new(move |_given, _cancel| {
                tested.push("test");
                Ok(ModelConnectivityResult::Success)
            })),
            None,
        );
        let result = service.test_model_connectivity(
            &ProviderSettingsConnectivityRequest {
                workspace_path: "/w".into(),
                workspace_identity: None,
                provider_id: "on".into(),
                model_id: "m-one".into(),
            },
            &CancelToken::new(),
        );
        assert_eq!(
            result,
            Err(ProviderConfigError::Cancelled(CancelReason::User))
        );
        assert_eq!(calls.take(), Vec::<String>::new());
    }

    /// The row of the mode `throws` is not played: the port's executor fails with a cancellation
    /// alone, which the last assert shows as one.
    #[test]
    fn the_remote_models_are_listed_without_ready() {
        let mut wrong = Vec::new();
        let mut unplayed = 0;
        for row in rows("catalog") {
            let mode = text(&row, "mode").to_owned();
            if mode == "throws" {
                unplayed += 1;
                continue;
            }
            let request: RemoteModelCatalogRequest =
                serde_json::from_value(row["request"].clone()).expect("a request");
            let calls = Calls::default();
            let executor: RemoteModelCatalogExecutor = {
                let (calls, mode, expected) = (calls.clone(), mode.clone(), request.clone());
                Box::new(move |given, _cancel| {
                    calls.push("list");
                    assert!(*given == expected, "another request was given");
                    let answer = if mode == "failure" {
                        json!({ "success": false, "message": "refused" })
                    } else {
                        json!({ "success": true, "models": ["m-one"] })
                    };
                    Ok(serde_json::from_value(answer).expect("an answer"))
                })
            };
            let service = create_provider_settings_service(
                Arc::new(ProviderSettingsFacade::new(Source::new(&calls), None)),
                Some(ready_double(&calls, true)),
                None,
                (mode != "absent").then_some(executor),
            );
            let result = service.list_remote_models(&request, &CancelToken::new());
            if shown(result) != row["result"] || json!(calls.take()) != row["calls"] {
                wrong.push(mode);
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
        assert_eq!(unplayed, 1);

        let request: RemoteModelCatalogRequest =
            serde_json::from_value(rows("catalog")[0]["request"].clone()).expect("a request");
        let service = create_provider_settings_service(
            Arc::new(ProviderSettingsFacade::new(
                Source::new(&Calls::default()),
                None,
            )),
            None,
            None,
            Some(Box::new(|_given, _cancel| Err(CancelReason::User))),
        );
        assert_eq!(
            service.list_remote_models(&request, &CancelToken::new()),
            Err(ProviderConfigError::Cancelled(CancelReason::User))
        );
    }

    #[test]
    fn the_descriptors_name_the_channels() {
        let names: Vec<_> = rows("descriptor")
            .iter()
            .map(|row| text(&row["descriptor"], "channelName").to_owned())
            .collect();
        assert_eq!(
            names,
            [
                I_PROVIDER_SETTINGS_SERVICE.channel_name,
                I_MODEL_SELECTION_SERVICE.channel_name,
            ]
        );
    }

    /// The limit of every wait below.
    const LIMIT: Duration = Duration::from_secs(20);

    #[derive(Default)]
    struct StageState {
        /// The call that is held.
        held: Option<String>,
        /// The threads that stand at the held call.
        waiting: usize,
        /// The threads that were started and have not ended.
        active: usize,
        calls: Vec<String>,
        fails: HashMap<String, String>,
    }

    /// Where ready and the default's read are held, made to fail and counted.
    #[derive(Default)]
    struct Stage {
        state: Mutex<StageState>,
        changed: Condvar,
    }

    impl Stage {
        fn state(&self) -> MutexGuard<'_, StageState> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        fn wait<'a>(&self, state: MutexGuard<'a, StageState>) -> MutexGuard<'a, StageState> {
            let (state, limit) = self
                .changed
                .wait_timeout(state, LIMIT)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            assert!(!limit.timed_out(), "a wait of the test reached its limit");
            state
        }

        fn step(self: &Arc<Self>, which: &str, cancel: &CancelToken) -> Result<(), Failure> {
            let stage = self.clone();
            let _awake = cancel.on_cancel(move |_reason| {
                drop(stage.state());
                stage.changed.notify_all();
            });
            let mut state = self.state();
            state.calls.push(which.to_owned());
            if state.held.as_deref() == Some(which) {
                state.waiting += 1;
                self.changed.notify_all();
                while state.held.as_deref() == Some(which) {
                    if let Err(error) = cancel.check() {
                        state.waiting -= 1;
                        return Err(error.into());
                    }
                    state = self.wait(state);
                }
            }
            let fails = state.fails.get(which).cloned();
            drop(state);
            match fails.as_deref() {
                None => Ok(()),
                Some("PANIC") => panic!("an invented panic"),
                Some("SCHEMA") => {
                    parse_provider_config(&json!({ "group": "invented-group", "surplus": 1 }))
                        .map(|_| ())
                }
                Some(message) => broken(message),
            }
        }

        fn release(&self) {
            let mut state = self.state();
            state.held = None;
            state.waiting = 0;
            self.changed.notify_all();
        }

        /// Counts a thread until the answer is dropped.
        fn enter(self: &Arc<Self>) -> Entered {
            self.state().active += 1;
            Entered(self.clone())
        }

        /// Waits until every thread has ended or stands at the held call.
        fn settle(&self) {
            let mut state = self.state();
            while state.active != state.waiting {
                state = self.wait(state);
            }
        }

        fn settle_ended(&self) {
            let mut state = self.state();
            while state.active != 0 {
                state = self.wait(state);
            }
        }
    }

    struct Entered(Arc<Stage>);

    impl Drop for Entered {
        fn drop(&mut self) {
            self.0.state().active -= 1;
            self.0.changed.notify_all();
        }
    }

    type Notified = Arc<dyn Fn() + Send + Sync>;

    #[derive(Default)]
    struct Defaults {
        stage: Arc<Stage>,
        configured: Mutex<Option<ModelSelection>>,
        listeners: Arc<Mutex<Vec<Notified>>>,
    }

    impl Defaults {
        fn publish(&self) {
            let listeners = self.listeners.lock().unwrap().clone();
            for listener in listeners {
                listener();
            }
        }
    }

    impl ModelSelectionConfiguredDefaultSource for Defaults {
        fn read(&self, cancel: &CancelToken) -> Result<Option<ModelSelection>, Failure> {
            self.stage.step("read", cancel)?;
            Ok(self.configured.lock().unwrap().clone())
        }

        fn on_did_change(&self, listener: Notified) -> Option<Subscription> {
            self.listeners.lock().unwrap().push(listener);
            let listeners = self.listeners.clone();
            Some(Subscription::new(move || listeners.lock().unwrap().clear()))
        }
    }

    #[derive(Default)]
    struct Warnings {
        lines: Mutex<Vec<String>>,
        panics: AtomicBool,
    }

    impl crate::logger::service_logger::ServiceLogSink for Warnings {
        fn log(&self, _line: &str) {
            panic!("the service logs warnings alone");
        }

        fn warn(&self, line: &str) {
            assert!(!self.panics.load(Ordering::SeqCst), "an invented panic");
            self.lines.lock().unwrap().push(line.to_owned());
        }

        fn error(&self, line: &str) {
            self.log(line);
        }
    }

    impl Warnings {
        /// Whether the lines since the last question end in `expected`, one by one.
        fn took(&self, expected: &[String]) -> bool {
            let lines = std::mem::take(&mut *self.lines.lock().unwrap());
            lines.len() == expected.len()
                && lines
                    .iter()
                    .zip(expected)
                    .all(|(line, expected)| line.ends_with(&format!(" {expected}")))
        }
    }

    /// A selection service over doubles, whose threads are counted.
    struct Stand {
        stage: Arc<Stage>,
        source: Arc<Source>,
        defaults: Arc<Defaults>,
        warnings: Arc<Warnings>,
        refuses_threads: Arc<AtomicBool>,
        service: Arc<ModelSelectionService>,
        heard: Arc<Mutex<Vec<Value>>>,
    }

    impl Stand {
        fn new() -> Self {
            let stage = Arc::<Stage>::default();
            let source = Source::new(&Calls::default());
            let defaults = Arc::new(Defaults {
                stage: stage.clone(),
                ..Default::default()
            });
            let warnings = Arc::<Warnings>::default();
            let refuses_threads = Arc::new(AtomicBool::new(false));
            let service = ModelSelectionService::new(
                Arc::new(ModelSelectionFacade::new(source.clone(), None, None)),
                Some({
                    let stage = stage.clone();
                    Arc::new(move |cancel: &CancelToken| stage.step("ready", cancel))
                }),
                Some(defaults.clone()),
                {
                    let (stage, refuses) = (stage.clone(), refuses_threads.clone());
                    Box::new(move |work| {
                        if refuses.load(Ordering::SeqCst) {
                            return false;
                        }
                        let entered = stage.enter();
                        Registry::global()
                            .try_spawn("test-selection-view", move || {
                                let _entered = entered;
                                work();
                            })
                            .is_ok()
                    })
                },
                ServiceLoggerOptions {
                    sink: Some(warnings.clone()),
                    ..Default::default()
                },
            );
            Stand {
                stage,
                source,
                defaults,
                warnings,
                refuses_threads,
                service,
                heard: Arc::default(),
            }
        }

        fn listen(&self) -> zc_rpc::foundation::Disposable {
            let heard = self.heard.clone();
            self.service
                .on_did_change()
                .listen(move |view| heard.lock().unwrap().push(selection_shown(view)))
        }

        fn take_heard(&self) -> Vec<Value> {
            std::mem::take(&mut self.heard.lock().unwrap())
        }

        fn fail(&self, which: &str, how: Option<&str>) {
            let mut state = self.stage.state();
            match how {
                Some(how) => state.fails.insert(which.to_owned(), how.to_owned()),
                None => state.fails.remove(which),
            };
        }

        fn change(&self) {
            self.source.publish(None);
            self.stage.settle();
        }
    }

    fn selection_shown(view: &ModelSelectionView) -> Value {
        let value = serde_json::to_value(view).expect("JSON");
        let providers: Vec<_> = view.providers.iter().map(|one| &one.provider_id).collect();
        let mut shown = json!({ "revision": view.revision, "providers": providers });
        for (name, short) in [
            ("preferredSelection", "preferred"),
            ("effectiveSelection", "effective"),
            ("selectionIssue", "issue"),
        ] {
            if let Some(member) = value.get(name) {
                shown[short] = member.clone();
            }
        }
        shown
    }

    /// What the port warns where the original's row holds its warning.
    fn warning_of(script: &str) -> String {
        let told = match script {
            "ready fails" => "ready: an error",
            "read fails" => "the configured default: an error",
            "read fails by a schema" => "the configured default: a schema error with 2 issues",
            other => panic!("the script {other} warns"),
        };
        format!("{REFRESH_FAILED}: {told}")
    }

    /// Every script, step by step. The port makes one view at a time, so in the script of two
    /// changes behind one ready the second asks ready behind the first: there the calls of the whole
    /// script are compared, in any order.
    #[test]
    fn the_scripts_of_the_selection_play_as_the_originals() {
        let mut wrong = Vec::new();
        for row in rows("selection") {
            let name = text(&row, "name");
            let one_by_one = name == "two changes behind one ready";
            let stand = Stand::new();
            let mut handle = None;
            let begun = Arc::new(Mutex::new(None));
            let (mut called, mut expected_calls) = (Vec::new(), Vec::new());
            let steps = row["steps"].as_array().expect("steps");
            let after = row["after"].as_array().expect("answers");
            assert_eq!(steps.len(), after.len());
            for (at, (step, after)) in steps.iter().zip(after).enumerate() {
                let what = step[0].as_str().expect("a step");
                let mut result = None;
                match what {
                    "listen" => handle = Some(stand.listen()),
                    "unlisten" => handle.take().expect("a handle").dispose(),
                    "publish" => stand.source.publish(step[1].as_i64()),
                    "default" => {
                        *stand.defaults.configured.lock().unwrap() =
                            serde_json::from_value(step[1].clone()).expect("a selection");
                    }
                    "defaultChanged" => stand.defaults.publish(),
                    "fail" => stand.fail(step[1].as_str().expect("a call"), step[2].as_str()),
                    "dispose" => stand.service.dispose(),
                    "view" => {
                        let input = step.get(1).map(|input| ModelSelectionViewInput {
                            selection: input.get("selection").map(|selection| {
                                serde_json::from_value(selection.clone()).expect("a selection")
                            }),
                        });
                        let view = stand.service.get_view(input.as_ref(), &CancelToken::new());
                        result = Some(shown(view.map(|view| selection_shown(&view))));
                    }
                    "begin" => {
                        let (service, begun) = (stand.service.clone(), begun.clone());
                        let entered = stand.stage.enter();
                        Registry::global()
                            .try_spawn("test-caller", move || {
                                let _entered = entered;
                                let view = service.get_view(None, &CancelToken::new());
                                *begun.lock().unwrap() =
                                    Some(shown(view.map(|view| selection_shown(&view))));
                            })
                            .expect("a thread");
                    }
                    "end" => {
                        stand.stage.settle_ended();
                        result = begun.lock().unwrap().take();
                    }
                    "hold" => stand.stage.state().held = step[1].as_str().map(str::to_owned),
                    "release" => stand.stage.release(),
                    other => panic!("no such step: {other}"),
                }
                stand.stage.settle();
                let calls = std::mem::take(&mut stand.stage.state().calls);
                let warned: Vec<_> = after["warnings"]
                    .as_array()
                    .expect("warnings")
                    .iter()
                    .map(|line| {
                        let line = line.as_str().expect("a line");
                        assert!(line.starts_with(REFRESH_FAILED), "another head");
                        warning_of(name)
                    })
                    .collect();
                let listeners = json!([
                    stand.source.listening(),
                    stand.defaults.listeners.lock().unwrap().len()
                ]);
                if result.as_ref() != after.get("result")
                    || !(one_by_one || json!(calls) == after["calls"])
                    || json!(stand.take_heard()) != after["heard"]
                    || !stand.warnings.took(&warned)
                    || listeners != after["listeners"]
                {
                    wrong.push(format!("{name}: step {at}, {what}"));
                }
                called.extend(calls);
                expected_calls.extend(ids(&after["calls"]));
            }
            called.sort();
            expected_calls.sort();
            if called != expected_calls {
                wrong.push(format!("{name}: its calls"));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn a_view_is_never_made_on_the_thread_that_reports_the_change() {
        let stand = Stand::new();
        let threads = Arc::new(Mutex::new(Vec::new()));
        let seen = threads.clone();
        stand.service.on_did_change().listen(move |_view| {
            seen.lock().unwrap().push(std::thread::current().id());
        });
        stand.change();
        stand.defaults.publish();
        stand.stage.settle();
        let threads = threads.lock().unwrap();
        assert_eq!(threads.len(), 2);
        assert!(!threads.contains(&std::thread::current().id()));
    }

    #[test]
    fn a_thread_that_cannot_be_started_drops_what_is_owed_and_warns_once() {
        let stand = Stand::new();
        stand.listen();
        stand.refuses_threads.store(true, Ordering::SeqCst);
        stand.change();
        assert!(
            stand
                .warnings
                .took(&[format!("{REFRESH_FAILED}: its thread could not be started")])
        );
        stand.refuses_threads.store(false, Ordering::SeqCst);
        stand.change();
        let revisions: Vec<_> = stand
            .take_heard()
            .iter()
            .map(|view| view["revision"].clone())
            .collect();
        assert_eq!(revisions, [2]);
        assert!(stand.warnings.took(&[]));
    }

    #[test]
    fn a_listener_that_panics_ends_its_view_alone() {
        let stand = Stand::new();
        let panics = Arc::new(AtomicBool::new(true));
        let armed = panics.clone();
        stand.service.on_did_change().listen(move |_view| {
            assert!(!armed.load(Ordering::SeqCst), "an invented panic");
        });
        stand.listen();
        stand.change();
        assert_eq!(stand.take_heard().len(), 0, "a later listener got the view");
        assert!(
            stand
                .warnings
                .took(&["ModelSelection View: a listener failed".to_owned()])
        );
        panics.store(false, Ordering::SeqCst);
        stand.change();
        assert_eq!(stand.take_heard().len(), 1, "the next change was lost");
    }

    #[test]
    fn a_panic_of_ready_or_of_the_read_ends_its_view_alone() {
        for (which, step) in [("ready", "ready"), ("read", "the configured default")] {
            let stand = Stand::new();
            stand.listen();
            stand.stage.state().held = Some(which.to_owned());
            stand.fail(which, Some("PANIC"));
            stand.change();
            stand.change();
            stand.stage.release();
            stand.stage.settle();
            let warning = format!("{REFRESH_FAILED}: {step}: a panic");
            assert!(
                stand.warnings.took(&[warning.clone(), warning]),
                "{which}: each change is warned of"
            );
            stand.fail(which, None);
            stand.change();
            assert_eq!(stand.take_heard().len(), 1, "{which}: the next change");
        }
    }

    /// The log's own panic is caught by nothing in the rebuild: the guard alone takes the mark back.
    #[test]
    fn a_thread_that_ends_in_a_panic_gives_the_mark_back() {
        let stand = Stand::new();
        stand.listen();
        stand.fail("ready", Some("no registry"));
        stand.warnings.panics.store(true, Ordering::SeqCst);
        stand.change();
        stand.warnings.panics.store(false, Ordering::SeqCst);
        stand.fail("ready", None);
        stand.change();
        assert_eq!(stand.take_heard().len(), 1);
    }

    #[test]
    fn a_dispose_ends_a_rebuild_that_waits() {
        for which in ["ready", "read"] {
            let stand = Stand::new();
            stand.listen();
            stand.stage.state().held = Some(which.to_owned());
            stand.change();
            assert_eq!(stand.stage.state().waiting, 1, "{which}: the rebuild waits");
            stand.service.dispose();
            // Nothing releases the held call: only the service's own token ends it.
            stand.stage.settle_ended();
            assert_eq!(stand.take_heard().len(), 0, "{which}: a view after the end");
            assert!(stand.warnings.took(&[]), "{which}: a warning after the end");
        }
    }

    /// A call under the service's lock would wait for itself here until the limit.
    #[test]
    fn a_listener_may_use_the_service_and_end_it() {
        let stand = Stand::new();
        let service = Arc::downgrade(&stand.service);
        let answers = Arc::new(Mutex::new(Vec::new()));
        let kept = answers.clone();
        stand.service.on_did_change().listen(move |view| {
            let service = service.upgrade().expect("the service");
            let own = service.get_view(None, &CancelToken::new());
            kept.lock().unwrap().push(own.is_ok_and(|own| own == *view));
            service.dispose();
        });
        stand.change();
        stand.change();
        assert_eq!(*answers.lock().unwrap(), [true]);
        assert_eq!(stand.source.listening(), 0);
    }

    #[test]
    fn the_listeners_of_the_service_do_not_keep_it() {
        let stand = Stand::new();
        let core = Arc::downgrade(&stand.service.core);
        let Stand {
            stage,
            source,
            defaults,
            service,
            ..
        } = stand;
        drop(service);
        assert!(core.upgrade().is_none());
        source.publish(None);
        defaults.publish();
        assert_eq!(stage.state().calls.len(), 0);
    }
}
