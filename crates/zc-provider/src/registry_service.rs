//! Port of `packages/provider/src/registry-service.ts`: the service that resolves the
//! configuration and account sources into the provider registry and publishes snapshots.
//!
//! Differences from the TypeScript:
//! - The refresh loop runs on its own thread (`zc_rt::registry`, named
//!   `provider-registry-refresh`); `start` and `refresh` block on a [`zc_rt::Deferred`] until the
//!   round covering the request settles and return promptly when the caller's token fires.
//! - The two source reads of a round run one after the other (the TypeScript `Promise.all` also
//!   waits for both); the first failure fails the round.
//! - `unknown` errors are the crate error [`ProviderConfigError`].

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use zc_rt::{CancelReason, CancelToken, Deferred, Resolver, deferred};

use crate::config::schema_validation::ProviderConfigError;
use crate::registry::{
    ModelSelection, ModelSelectionValidation, ProviderRegistry, ProviderRegistryView,
};
use crate::resolver::{
    Provider, ProviderConfigResolution, ProviderConfigResolver, ProviderConfigResolverInput,
    ProviderModel,
};
use crate::sources::{
    AccountProviderConfigSnapshot, Listeners, ProviderConfigSnapshot, ProviderSource, Subscription,
};

/// The revisions of the two sources a snapshot was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRegistrySourceRevisions {
    /// The configuration revision.
    pub config: String,
    /// The account revision.
    pub account: String,
}

/// One published state of the service.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRegistryServiceSnapshot {
    /// The source revisions.
    pub source_revisions: ProviderRegistrySourceRevisions,
    /// The configuration snapshot.
    pub config: Arc<ProviderConfigSnapshot>,
    /// The account snapshot.
    pub account: Arc<AccountProviderConfigSnapshot>,
    /// The resolution.
    pub resolution: ProviderConfigResolution,
    /// The registry view.
    pub registry: Arc<ProviderRegistryView>,
}

/// A published change.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRegistryServiceChangedEvent {
    /// The new snapshot.
    pub snapshot: Arc<ProviderRegistryServiceSnapshot>,
    /// The reasons of the round.
    pub reasons: Vec<String>,
}

/// A failed round.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRegistryServiceRefreshErrorEvent {
    /// What failed.
    pub error: ProviderConfigError,
    /// The reasons of the round.
    pub reasons: Vec<String>,
}

/// The configuration source.
pub type RegistryConfigSource = Arc<dyn ProviderSource<Arc<ProviderConfigSnapshot>>>;

/// The account source.
pub type RegistryAccountSource = Arc<dyn ProviderSource<Arc<AccountProviderConfigSnapshot>>>;

/// The dependencies of [`ProviderRegistryService`].
#[derive(Clone)]
pub struct ProviderRegistryServiceDependencies {
    /// The configuration layers.
    pub config_source: RegistryConfigSource,
    /// The account layer.
    pub account_source: RegistryAccountSource,
    /// The resolver (a new one when absent).
    pub resolver: Option<ProviderConfigResolver>,
}

type SnapshotResult = Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError>;

struct RefreshWaiter {
    generation: u64,
    resolver: Resolver<SnapshotResult>,
}

#[derive(Default)]
struct State {
    source_subscriptions: Vec<Subscription>,
    pending_reasons: Vec<String>,
    refresh_waiters: Vec<RefreshWaiter>,
    snapshot: Option<Arc<ProviderRegistryServiceSnapshot>>,
    requested_generation: u64,
    completed_generation: u64,
    refresh_in_flight: bool,
    started: bool,
    disposed: bool,
}

struct Inner {
    config_source: RegistryConfigSource,
    account_source: RegistryAccountSource,
    resolver: ProviderConfigResolver,
    registry: ProviderRegistry,
    change_listeners: Listeners<ProviderRegistryServiceChangedEvent>,
    error_listeners: Listeners<ProviderRegistryServiceRefreshErrorEvent>,
    cancel: CancelToken,
    state: Mutex<State>,
}

fn disposed_error() -> ProviderConfigError {
    ProviderConfigError::Failed("ProviderRegistryService 已 dispose".to_string())
}

/// The registry service.
pub struct ProviderRegistryService {
    inner: Arc<Inner>,
}

impl ProviderRegistryService {
    /// A service that has not started yet.
    pub fn new(dependencies: ProviderRegistryServiceDependencies) -> Self {
        ProviderRegistryService {
            inner: Arc::new(Inner {
                config_source: dependencies.config_source,
                account_source: dependencies.account_source,
                resolver: dependencies.resolver.unwrap_or_default(),
                registry: ProviderRegistry::new(Vec::new())
                    .expect("an empty registry has no duplicate ids"),
                change_listeners: Listeners::new(),
                error_listeners: Listeners::new(),
                cancel: CancelToken::new(),
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Subscribes to both sources and waits for the first snapshot.
    pub fn start(&self, cancel: &CancelToken) -> Result<(), ProviderConfigError> {
        self.inner.assert_not_disposed()?;
        let first_start = {
            let mut state = self.inner.lock();
            let first = !state.started;
            state.started = true;
            first
        };
        if first_start {
            let subscriptions = vec![
                self.inner
                    .config_source
                    .on_did_change(source_listener(&self.inner, "config")),
                self.inner
                    .account_source
                    .on_did_change(source_listener(&self.inner, "account")),
            ];
            self.inner.lock().source_subscriptions.extend(subscriptions);
            Inner::request_refresh(&self.inner, "start").wait(cancel)??;
            return Ok(());
        }
        // Start only provides readiness; business reads must use `get_snapshot` and never keep
        // the first start snapshot for long.
        if self.inner.lock().snapshot.is_none() {
            Inner::request_refresh(&self.inner, "start").wait(cancel)??;
        }
        Ok(())
    }

    /// Requests a new round and waits for its snapshot. `reason` defaults to `"explicit"`.
    pub fn refresh(
        &self,
        reason: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderRegistryServiceSnapshot>, ProviderConfigError> {
        self.inner.assert_not_disposed()?;
        if !self.inner.lock().started {
            return Err(ProviderConfigError::Failed(
                "ProviderRegistryService 必须先 start() 再 refresh()".to_string(),
            ));
        }
        Inner::request_refresh(&self.inner, reason.unwrap_or("explicit")).wait(cancel)?
    }

    /// The last published snapshot.
    pub fn get_snapshot(&self) -> Option<Arc<ProviderRegistryServiceSnapshot>> {
        self.inner.lock().snapshot.clone()
    }

    /// The registry view.
    pub fn get_view(&self) -> Arc<ProviderRegistryView> {
        self.inner.registry.get_view()
    }

    /// The registry providers.
    pub fn list_providers(&self) -> Vec<Provider> {
        self.inner.registry.list_providers()
    }

    /// One registry provider.
    pub fn get_provider(&self, provider_id: &str) -> Option<Provider> {
        self.inner.registry.get_provider(provider_id)
    }

    /// One registry model.
    pub fn get_model(&self, provider_id: &str, model_id: &str) -> Option<ProviderModel> {
        self.inner.registry.get_model(provider_id, model_id)
    }

    /// Checks a selection against the registry.
    pub fn validate_selection(&self, selection: &ModelSelection) -> ModelSelectionValidation {
        self.inner.registry.validate_selection(selection)
    }

    /// Calls `listener` after every published change.
    pub fn on_did_change(
        &self,
        listener: Arc<dyn Fn(&ProviderRegistryServiceChangedEvent) + Send + Sync>,
    ) -> Subscription {
        self.inner.change_listeners.add(listener)
    }

    /// Calls `listener` after every failed round.
    pub fn on_did_refresh_error(
        &self,
        listener: Arc<dyn Fn(&ProviderRegistryServiceRefreshErrorEvent) + Send + Sync>,
    ) -> Subscription {
        self.inner.error_listeners.add(listener)
    }

    /// Stops listening to the sources and rejects every waiting request.
    pub fn dispose(&self) {
        let (subscriptions, waiters) = {
            let mut state = self.inner.lock();
            if state.disposed {
                return;
            }
            state.disposed = true;
            (
                std::mem::take(&mut state.source_subscriptions),
                std::mem::take(&mut state.refresh_waiters),
            )
        };
        for subscription in subscriptions {
            subscription.unsubscribe();
        }
        self.inner.cancel.cancel(CancelReason::Other(
            "ProviderRegistryService 已 dispose".to_string(),
        ));
        for waiter in waiters {
            waiter.resolver.resolve(Err(disposed_error()));
        }
        self.inner.change_listeners.clear();
        self.inner.error_listeners.clear();
    }
}

fn source_listener(inner: &Arc<Inner>, source: &'static str) -> crate::sources::ChangeListener {
    let weak: Weak<Inner> = Arc::downgrade(inner);
    Arc::new(move |reason: &str| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        if inner.lock().disposed {
            return;
        }
        let reason = if reason.is_empty() { "changed" } else { reason };
        // A background refresh driven by a source is reported through
        // `on_did_refresh_error`; nobody waits for its result.
        drop(Inner::request_refresh(
            &inner,
            &format!("{source}:{reason}"),
        ));
    })
}

enum RoundOutcome {
    Done,
    Continue,
    Failed,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn assert_not_disposed(&self) -> Result<(), ProviderConfigError> {
        if self.lock().disposed {
            Err(disposed_error())
        } else {
            Ok(())
        }
    }

    fn request_refresh(this: &Arc<Inner>, reason: &str) -> Deferred<SnapshotResult> {
        let (resolver, pending) = deferred();
        let start = {
            let mut state = this.lock();
            state.requested_generation += 1;
            let generation = state.requested_generation;
            if !state
                .pending_reasons
                .iter()
                .any(|existing| existing == reason)
            {
                state.pending_reasons.push(reason.to_string());
            }
            state.refresh_waiters.push(RefreshWaiter {
                generation,
                resolver,
            });
            let start = !state.refresh_in_flight && !state.disposed;
            if start {
                state.refresh_in_flight = true;
            }
            start
        };
        if start {
            let inner = this.clone();
            drop(zc_rt::registry::spawn(
                "provider-registry-refresh",
                move || Inner::refresh_thread(&inner),
            ));
        }
        pending
    }

    fn refresh_thread(this: &Arc<Inner>) {
        loop {
            if let Err(error) = this.run_refresh_loop() {
                let generation = this.lock().requested_generation;
                this.reject_refresh_waiters(generation, &error);
            }
            let mut state = this.lock();
            if state.disposed || state.completed_generation >= state.requested_generation {
                state.refresh_in_flight = false;
                return;
            }
        }
    }

    fn run_refresh_loop(&self) -> Result<(), ProviderConfigError> {
        let mut reasons: Vec<String> = Vec::new();
        loop {
            let generation = {
                let mut state = self.lock();
                if state.completed_generation >= state.requested_generation {
                    return Ok(());
                }
                for reason in std::mem::take(&mut state.pending_reasons) {
                    if !reasons.contains(&reason) {
                        reasons.push(reason);
                    }
                }
                state.requested_generation
            };
            match self.run_round(generation, &mut reasons)? {
                RoundOutcome::Done | RoundOutcome::Failed => return Ok(()),
                RoundOutcome::Continue => {}
            }
        }
    }

    fn run_round(
        &self,
        generation: u64,
        reasons: &mut Vec<String>,
    ) -> Result<RoundOutcome, ProviderConfigError> {
        let sources = self
            .config_source
            .read(&self.cancel)
            .and_then(|config| Ok((config, self.account_source.read(&self.cancel)?)));
        let (config, account) = match sources {
            Ok(sources) => sources,
            Err(error) => {
                {
                    let mut state = self.lock();
                    if generation < state.requested_generation {
                        return Ok(RoundOutcome::Continue);
                    }
                    state.completed_generation = generation;
                }
                self.emit_refresh_error(&error, reasons);
                self.reject_refresh_waiters(generation, &error);
                return Ok(RoundOutcome::Failed);
            }
        };

        if generation < self.lock().requested_generation {
            return Ok(RoundOutcome::Continue);
        }
        self.assert_not_disposed()?;

        if account.based_on_zcode_builtin_revision != config.zcode_builtin_revision {
            // The Built-in layer changed while the account still rests on old facts: keep serving
            // the last complete registry. This generation ends; the account source's next change
            // publishes the final combination at once.
            let snapshot = {
                let mut state = self.lock();
                state.completed_generation = generation;
                state.snapshot.clone()
            };
            if let Some(snapshot) = snapshot {
                self.resolve_refresh_waiters(generation, &snapshot);
            }
            reasons.clear();
            return Ok(RoundOutcome::Continue);
        }

        let same = {
            let state = self.lock();
            state
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| {
                    snapshot.source_revisions.config == config.revision
                        && snapshot.source_revisions.account == account.revision
                })
                .then(|| state.snapshot.clone())
                .flatten()
        };
        if let Some(snapshot) = same {
            self.lock().completed_generation = generation;
            self.resolve_refresh_waiters(generation, &snapshot);
            reasons.clear();
            return Ok(RoundOutcome::Continue);
        }

        let published = self
            .resolver
            .resolve(&ProviderConfigResolverInput {
                zcode_builtin_providers: config.zcode_builtin_providers.clone(),
                zcode_builtin_provider_templates: Some(
                    config.zcode_builtin_provider_templates.clone(),
                ),
                personal_providers: config.personal_providers.clone(),
                zcode_builtin_model_rules: config.zcode_builtin_model_rules.clone(),
                personal_models: config.personal_models.clone(),
                account_providers: account.providers.clone(),
                account_states: account.states.clone(),
                personal_provider_order: config.personal_provider_order.clone(),
            })
            .and_then(|resolution| {
                self.registry
                    .replace(resolution.registry_providers.clone(), &reasons.join(","))?;
                Ok(resolution)
            });
        match published {
            Ok(resolution) => {
                let snapshot = Arc::new(ProviderRegistryServiceSnapshot {
                    source_revisions: ProviderRegistrySourceRevisions {
                        config: config.revision.clone(),
                        account: account.revision.clone(),
                    },
                    config: config.clone(),
                    account: account.clone(),
                    resolution,
                    registry: self.registry.get_view(),
                });
                {
                    let mut state = self.lock();
                    state.snapshot = Some(snapshot.clone());
                    state.completed_generation = generation;
                }
                self.resolve_refresh_waiters(generation, &snapshot);
                self.change_listeners
                    .emit(&ProviderRegistryServiceChangedEvent {
                        snapshot,
                        reasons: reasons.clone(),
                    });
                reasons.clear();
                Ok(RoundOutcome::Continue)
            }
            Err(error) => {
                self.lock().completed_generation = generation;
                self.emit_refresh_error(&error, reasons);
                self.reject_refresh_waiters(generation, &error);
                Ok(RoundOutcome::Done)
            }
        }
    }

    fn take_waiters(&self, generation: u64) -> Vec<RefreshWaiter> {
        let mut state = self.lock();
        let (settled, remaining): (Vec<RefreshWaiter>, Vec<RefreshWaiter>) =
            std::mem::take(&mut state.refresh_waiters)
                .into_iter()
                .partition(|waiter| waiter.generation <= generation);
        state.refresh_waiters = remaining;
        settled
    }

    fn resolve_refresh_waiters(
        &self,
        generation: u64,
        snapshot: &Arc<ProviderRegistryServiceSnapshot>,
    ) {
        for waiter in self.take_waiters(generation) {
            waiter.resolver.resolve(Ok(snapshot.clone()));
        }
    }

    fn reject_refresh_waiters(&self, generation: u64, error: &ProviderConfigError) {
        for waiter in self.take_waiters(generation) {
            waiter.resolver.resolve(Err(error.clone()));
        }
    }

    fn emit_refresh_error(&self, error: &ProviderConfigError, reasons: &[String]) {
        self.error_listeners
            .emit(&ProviderRegistryServiceRefreshErrorEvent {
                error: error.clone(),
                reasons: reasons.to_vec(),
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account_provider_state::AccountProviderStates;
    use crate::config::model_config::ModelConfigRules;
    use crate::config::provider_config::{ProviderConfigMap, ProviderTemplateMap};
    use crate::sources::{
        ChangeListener, MutableAccountProviderConfigSource, create_account_provider_config_snapshot,
    };

    struct FixedConfigSource(Arc<ProviderConfigSnapshot>);

    impl ProviderSource<Arc<ProviderConfigSnapshot>> for FixedConfigSource {
        fn read(
            &self,
            _cancel: &CancelToken,
        ) -> Result<Arc<ProviderConfigSnapshot>, ProviderConfigError> {
            Ok(self.0.clone())
        }

        fn on_did_change(&self, _listener: ChangeListener) -> Subscription {
            Subscription::noop()
        }
    }

    fn config() -> Arc<ProviderConfigSnapshot> {
        Arc::new(ProviderConfigSnapshot {
            revision: "c1".to_string(),
            zcode_builtin_revision: "b1".to_string(),
            personal_revision: "p1".to_string(),
            zcode_builtin_providers: ProviderConfigMap::empty(),
            zcode_builtin_provider_templates: ProviderTemplateMap::empty(),
            personal_providers: ProviderConfigMap::empty(),
            zcode_builtin_model_rules: ModelConfigRules::empty(),
            personal_models: ModelConfigRules::empty(),
            personal_provider_order: None,
        })
    }

    #[test]
    fn start_publishes_once_the_account_layer_matches_the_builtin_revision() {
        let account = Arc::new(MutableAccountProviderConfigSource::new());
        account.replace(
            create_account_provider_config_snapshot(
                "b1",
                ProviderConfigMap::empty(),
                Some(AccountProviderStates::new()),
            ),
            None,
        );
        let service = ProviderRegistryService::new(ProviderRegistryServiceDependencies {
            config_source: Arc::new(FixedConfigSource(config())),
            account_source: account,
            resolver: None,
        });
        let cancel = CancelToken::new();
        assert!(service.refresh(None, &cancel).is_err());
        service.start(&cancel).expect("start resolves");
        let snapshot = service.get_snapshot().expect("a snapshot is published");
        assert_eq!(snapshot.source_revisions.config, "c1");
        assert_eq!(snapshot.registry.revision, 1);
        let again = service.refresh(None, &cancel).expect("refresh resolves");
        assert!(Arc::ptr_eq(&again, &snapshot));
        service.dispose();
    }
}
