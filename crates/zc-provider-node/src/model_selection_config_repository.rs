//! Port of `packages/provider-node/src/model-selection-config-repository.ts`: the default model
//! selection, stored as one field of the personal provider configuration file.
//!
//! Differences from the TypeScript: methods block and take a cancel token; the subscriptions the
//! repository hands out are tracked so `dispose` can remove them.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::{PersonalProviderConfigRepository, ProviderConfigLayerUpdate};
use zc_provider::registry::ModelSelection;
use zc_provider::sources::{ChangeListener, Subscription};
use zc_rt::CancelToken;

/// The options of [`NodeModelSelectionConfigRepository`].
#[derive(Clone)]
pub struct NodeModelSelectionConfigRepositoryOptions {
    /// The shared personal repository.
    pub personal_repository: Arc<dyn PersonalProviderConfigRepository>,
}

/// The default selection is only one field of the personal file; IO, locking and change
/// notification belong to the same repository.
pub struct NodeModelSelectionConfigRepository {
    personal: Arc<dyn PersonalProviderConfigRepository>,
    subscriptions: Arc<Mutex<Vec<(u64, Subscription)>>>,
    next_id: AtomicU64,
    disposed: AtomicBool,
}

impl NodeModelSelectionConfigRepository {
    /// A repository over the personal repository.
    pub fn new(options: NodeModelSelectionConfigRepositoryOptions) -> Self {
        NodeModelSelectionConfigRepository {
            personal: options.personal_repository,
            subscriptions: Arc::new(Mutex::new(Vec::new())),
            next_id: AtomicU64::new(0),
            disposed: AtomicBool::new(false),
        }
    }

    fn assert_not_disposed(&self) -> Result<(), ProviderConfigError> {
        if self.disposed.load(Ordering::SeqCst) {
            Err(ProviderConfigError::Failed(
                "NodeModelSelectionConfigRepository 已 dispose".to_string(),
            ))
        } else {
            Ok(())
        }
    }

    /// The configured default selection.
    pub fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Option<ModelSelection>, ProviderConfigError> {
        self.assert_not_disposed()?;
        Ok(self.personal.read(cancel)?.default_model_selection.clone())
    }

    /// Stores (or clears) the configured default selection.
    pub fn save_configured_default(
        &self,
        selection: Option<&ModelSelection>,
        cancel: &CancelToken,
    ) -> Result<Option<ModelSelection>, ProviderConfigError> {
        self.assert_not_disposed()?;
        let snapshot = self.personal.update(
            &mut |current| {
                Ok(ProviderConfigLayerUpdate {
                    providers: current.providers.clone(),
                    provider_templates: current.provider_templates.clone(),
                    models: current.models.clone(),
                    provider_order: current.provider_order.clone(),
                    default_model_selection: selection.cloned(),
                })
            },
            cancel,
        )?;
        Ok(snapshot.default_model_selection.clone())
    }

    /// Calls `listener` after every change of the personal file.
    pub fn on_did_change(
        &self,
        listener: ChangeListener,
    ) -> Result<Subscription, ProviderConfigError> {
        self.assert_not_disposed()?;
        let inner = self.personal.on_did_change(listener);
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.subscriptions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((id, inner));
        let subscriptions = Arc::downgrade(&self.subscriptions);
        Ok(Subscription::new(move || {
            let Some(subscriptions) = subscriptions.upgrade() else {
                return;
            };
            let removed = {
                let mut list = subscriptions
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                list.iter()
                    .position(|(existing, _)| *existing == id)
                    .map(|index| list.remove(index).1)
            };
            if let Some(subscription) = removed {
                subscription.unsubscribe();
            }
        }))
    }

    /// Removes the subscriptions; the shared personal repository stays (the configuration
    /// runtime owns its lifecycle).
    pub fn dispose(&self) {
        if self.disposed.swap(true, Ordering::SeqCst) {
            return;
        }
        let subscriptions = std::mem::take(
            &mut *self
                .subscriptions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for (_, subscription) in subscriptions {
            subscription.unsubscribe();
        }
    }
}
