//! Port of `packages/provider/src/account-provider-service.ts`: the service that keeps the third
//! provider configuration overlay layer projected from the current account state.
//!
//! Differences from the TypeScript:
//! - The refresh loop runs on its own thread (`zc_rt::registry`, named
//!   `account-provider-refresh`); `read` and `refresh` block on a [`zc_rt::Deferred`] until the
//!   round that covers the request settles, and return promptly when the caller's cancel token
//!   fires. One thread runs all queued rounds; it ends when no reason is pending.
//! - A concurrent first `read` while a round is in flight waits for the round that covers the
//!   current request generation (the TypeScript returns the in-flight promise of the whole loop;
//!   both settle with the same snapshot, the Rust one possibly earlier).
//! - The resolver is a blocking closure taking a cancel token; `unknown` errors are the crate
//!   error [`ProviderConfigError`].
//! - `dispose` also cancels the token the loop passes to the source and the resolver.

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use zc_rt::{CancelReason, CancelToken, Resolver, deferred};

use crate::account_provider_state::AccountProviderStates;
use crate::config::provider_config::ProviderConfigMap;
use crate::config::schema_validation::ProviderConfigError;
use crate::sources::{
    AccountProviderConfigSnapshot, ChangeListener, Listeners, ProviderConfigSnapshot,
    ProviderSource, Subscription, create_account_provider_config_snapshot,
    create_fail_closed_account_provider_config_snapshot,
};

/// What the injected account resolver receives.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountProviderResolveInput {
    /// The Built-in revision the providers come from.
    pub config_revision: String,
    /// The configured (Built-in) providers.
    pub configured_providers: ProviderConfigMap,
    /// The overlays of the last published snapshot.
    pub previous_providers: ProviderConfigMap,
    /// The states of the last published snapshot.
    pub previous_states: Option<AccountProviderStates>,
    /// Why this round runs.
    pub reasons: Option<Vec<String>>,
}

/// What the injected account resolver returns.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountProviderResolution {
    /// The account overlays.
    pub providers: ProviderConfigMap,
    /// The account states.
    pub states: AccountProviderStates,
}

/// The injected account resolver (login, entitlement and team connection queries).
pub type AccountProviderResolver = Arc<
    dyn Fn(
            &AccountProviderResolveInput,
            &CancelToken,
        ) -> Result<AccountProviderResolution, ProviderConfigError>
        + Send
        + Sync,
>;

/// The configuration source of the service.
pub type ProviderConfigSource = Arc<dyn ProviderSource<Arc<ProviderConfigSnapshot>>>;

/// The dependencies of [`AccountProviderService`].
#[derive(Clone)]
pub struct AccountProviderServiceDependencies {
    /// The Built-in and personal configuration.
    pub config_source: ProviderConfigSource,
    /// The account resolver.
    pub resolve: AccountProviderResolver,
}

/// A failed background refresh.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountProviderServiceRefreshErrorEvent {
    /// What failed.
    pub error: ProviderConfigError,
    /// The reasons of the failed round.
    pub reasons: Vec<String>,
}

type SnapshotResult = Result<Arc<AccountProviderConfigSnapshot>, ProviderConfigError>;

struct RefreshWaiter {
    generation: u64,
    resolver: Resolver<SnapshotResult>,
}

#[derive(Default)]
struct State {
    pending_reasons: Vec<String>,
    config_subscription: Option<Subscription>,
    snapshot: Option<Arc<AccountProviderConfigSnapshot>>,
    refresh_in_flight: bool,
    requested_generation: u64,
    refresh_waiters: Vec<RefreshWaiter>,
    started: bool,
    disposed: bool,
}

struct Inner {
    config_source: ProviderConfigSource,
    resolve: AccountProviderResolver,
    change_listeners: Listeners<str>,
    error_listeners: Listeners<AccountProviderServiceRefreshErrorEvent>,
    cancel: CancelToken,
    state: Mutex<State>,
}

fn disposed_error() -> ProviderConfigError {
    ProviderConfigError::Failed("AccountProviderService 已 dispose".to_string())
}

/// Maintains the third provider configuration overlay layer projected from the current account
/// state.
///
/// The service only orchestrates the configuration source, refreshes and last-known-good
/// publication; the concrete login, entitlement and team connection queries are injected by the
/// outer resolver, so this crate depends on no file, network or OAuth implementation.
pub struct AccountProviderService {
    inner: Arc<Inner>,
}

impl AccountProviderService {
    /// A service that has not started yet.
    pub fn new(dependencies: AccountProviderServiceDependencies) -> Self {
        AccountProviderService {
            inner: Arc::new(Inner {
                config_source: dependencies.config_source,
                resolve: dependencies.resolve,
                change_listeners: Listeners::new(),
                error_listeners: Listeners::new(),
                cancel: CancelToken::new(),
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Requests a new round and waits for its snapshot. `reason` defaults to `"explicit"`.
    pub fn refresh(
        &self,
        reason: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<Arc<AccountProviderConfigSnapshot>, ProviderConfigError> {
        self.inner.assert_not_disposed()?;
        Inner::ensure_started(&self.inner);
        let pending = Inner::request_refresh(&self.inner, reason.unwrap_or("explicit"));
        wait_for(pending, cancel)
    }

    /// Calls `listener` with the reasons of every failed round.
    pub fn on_did_refresh_error(
        &self,
        listener: Arc<dyn Fn(&AccountProviderServiceRefreshErrorEvent) + Send + Sync>,
    ) -> Subscription {
        self.inner.error_listeners.add(listener)
    }

    /// Stops listening to the source and rejects every waiting request.
    pub fn dispose(&self) {
        let (subscription, waiters) = {
            let mut state = self.inner.lock();
            if state.disposed {
                return;
            }
            state.disposed = true;
            (
                state.config_subscription.take(),
                std::mem::take(&mut state.refresh_waiters),
            )
        };
        if let Some(subscription) = subscription {
            subscription.unsubscribe();
        }
        self.inner.cancel.cancel(CancelReason::Other(
            "AccountProviderService 已 dispose".to_string(),
        ));
        for waiter in waiters {
            waiter.resolver.resolve(Err(disposed_error()));
        }
        self.inner.change_listeners.clear();
        self.inner.error_listeners.clear();
    }
}

fn wait_for(
    pending: zc_rt::Deferred<SnapshotResult>,
    cancel: &CancelToken,
) -> Result<Arc<AccountProviderConfigSnapshot>, ProviderConfigError> {
    pending.wait(cancel)?
}

impl ProviderSource<Arc<AccountProviderConfigSnapshot>> for AccountProviderService {
    fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<AccountProviderConfigSnapshot>, ProviderConfigError> {
        self.inner.assert_not_disposed()?;
        Inner::ensure_started(&self.inner);
        let pending = {
            let mut state = self.inner.lock();
            if let Some(snapshot) = &state.snapshot {
                return Ok(snapshot.clone());
            }
            if state.refresh_in_flight {
                // A concurrent first read is no new account fact; it must not queue a second
                // round that would overwrite the fail-closed start result of the first.
                let (resolver, pending) = deferred();
                let generation = state.requested_generation;
                state.refresh_waiters.push(RefreshWaiter {
                    generation,
                    resolver,
                });
                Some(pending)
            } else {
                None
            }
        };
        let pending = match pending {
            Some(pending) => pending,
            None => Inner::request_refresh(&self.inner, "start"),
        };
        wait_for(pending, cancel)
    }

    fn on_did_change(&self, listener: ChangeListener) -> Subscription {
        self.inner.change_listeners.add(listener)
    }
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

    fn ensure_started(this: &Arc<Inner>) {
        {
            let mut state = this.lock();
            if state.started {
                return;
            }
            state.started = true;
        }
        let weak: Weak<Inner> = Arc::downgrade(this);
        let subscription = this
            .config_source
            .on_did_change(Arc::new(move |reason: &str| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let reason = if reason.is_empty() { "changed" } else { reason };
                // A background failure driven by the source is reported through
                // `on_did_refresh_error`; the last successful snapshot stays.
                drop(Inner::request_refresh(&inner, &format!("config:{reason}")));
            }));
        let mut state = this.lock();
        if state.disposed {
            drop(state);
            subscription.unsubscribe();
        } else {
            state.config_subscription = Some(subscription);
        }
    }

    fn request_refresh(this: &Arc<Inner>, reason: &str) -> zc_rt::Deferred<SnapshotResult> {
        // The round in flight started before this request; the settings and account identity
        // it read may since have been changed by the requester (provisioning writes a setting,
        // then swaps the credential). Reusing it would report its stale failure as the result
        // of this request. `refresh` returns a round that covers the state after the request.
        let (resolver, pending) = deferred();
        let start = {
            let mut state = this.lock();
            if state.disposed {
                drop(state);
                resolver.resolve(Err(disposed_error()));
                return pending;
            }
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
            let start = !state.refresh_in_flight;
            state.refresh_in_flight = true;
            start
        };
        if start {
            let inner = this.clone();
            drop(zc_rt::registry::spawn(
                "account-provider-refresh",
                move || Inner::refresh_thread(&inner),
            ));
        }
        pending
    }

    fn refresh_thread(this: &Arc<Inner>) {
        loop {
            // A failed round leaves the loop early; events that arrived meanwhile are still
            // pending and need the next round, or the account state would stay on the old
            // snapshot until another outside event. Later rounds have no direct caller: their
            // errors were published through `on_did_refresh_error` and last-known-good stays.
            drop(this.run_refresh_loop());
            let mut state = this.lock();
            if state.disposed || state.pending_reasons.is_empty() {
                state.refresh_in_flight = false;
                return;
            }
        }
    }

    fn run_refresh_loop(&self) -> SnapshotResult {
        let mut latest = self.lock().snapshot.clone();
        loop {
            // Every request made before this round started is answered by its result; requests
            // that arrive after it started are left to the next round.
            let (generation, reasons) = {
                let mut state = self.lock();
                if state.pending_reasons.is_empty() {
                    break;
                }
                (
                    state.requested_generation,
                    std::mem::take(&mut state.pending_reasons),
                )
            };
            let mut config: Option<Arc<ProviderConfigSnapshot>> = None;
            let outcome = self.run_round(&mut config, &latest, &reasons);
            match outcome {
                Ok(RoundOutcome::Superseded) => {
                    let mut state = self.lock();
                    if !state
                        .pending_reasons
                        .iter()
                        .any(|reason| reason == "superseded-resolution")
                    {
                        state
                            .pending_reasons
                            .push("superseded-resolution".to_string());
                    }
                }
                Ok(RoundOutcome::Unchanged) => {
                    if let Some(snapshot) = &latest {
                        self.resolve_refresh_waiters(generation, snapshot);
                    }
                }
                Ok(RoundOutcome::Published(next)) => {
                    let had_snapshot = latest.is_some();
                    latest = Some(next.clone());
                    self.lock().snapshot = Some(next.clone());
                    self.resolve_refresh_waiters(generation, &next);
                    if had_snapshot {
                        self.change_listeners.emit(&reasons.join(","));
                    }
                }
                Err(error) => {
                    self.error_listeners
                        .emit(&AccountProviderServiceRefreshErrorEvent {
                            error: error.clone(),
                            reasons: reasons.clone(),
                        });
                    if let (None, Some(config)) = (&latest, &config) {
                        // A failed first network/credential resolution was treated as the ready
                        // barrier of the whole registry, so even API and personal providers that
                        // do not depend on the account could not start. An unknown account must
                        // only fail closed explicitly.
                        let fallback =
                            Arc::new(create_fail_closed_account_provider_config_snapshot(config));
                        latest = Some(fallback.clone());
                        self.lock().snapshot = Some(fallback.clone());
                        self.resolve_refresh_waiters(generation, &fallback);
                        continue;
                    }
                    // Only the requests made before this round are rejected; later ones are still
                    // pending and the next round answers them.
                    self.reject_refresh_waiters(generation, &error);
                    return Err(error);
                }
            }
        }
        latest.ok_or_else(|| {
            ProviderConfigError::Failed("Account Provider Service 尚未产生快照".to_string())
        })
    }

    fn run_round(
        &self,
        config_slot: &mut Option<Arc<ProviderConfigSnapshot>>,
        latest: &Option<Arc<AccountProviderConfigSnapshot>>,
        reasons: &[String],
    ) -> Result<RoundOutcome, ProviderConfigError> {
        let config = self.config_source.read(&self.cancel)?;
        *config_slot = Some(config.clone());
        let resolution = (self.resolve)(
            &AccountProviderResolveInput {
                config_revision: config.zcode_builtin_revision.clone(),
                configured_providers: config.zcode_builtin_providers.clone(),
                previous_providers: latest
                    .as_ref()
                    .map(|snapshot| snapshot.providers.clone())
                    .unwrap_or_default(),
                previous_states: latest.as_ref().and_then(|snapshot| snapshot.states.clone()),
                reasons: Some(reasons.to_vec()),
            },
            &self.cancel,
        )?;
        // The account snapshot already states where the overlay comes from; the injected
        // resolver and the account schema own the targets and field boundaries. Gating again
        // by the Built-in `access.type` would wrongly refuse the entitled-only overlay the
        // account layer publishes for an off-peak provider and keep the whole registry from
        // starting.
        self.assert_not_disposed()?;
        // A query can span a Built-in or credential update; a stale round is dropped, never
        // published briefly and corrected afterwards.
        let current_config = self.config_source.read(&self.cancel)?;
        self.assert_not_disposed()?;
        let has_pending = !self.lock().pending_reasons.is_empty();
        if has_pending || current_config.zcode_builtin_revision != config.zcode_builtin_revision {
            return Ok(RoundOutcome::Superseded);
        }
        let next = create_account_provider_config_snapshot(
            &config.zcode_builtin_revision,
            resolution.providers,
            Some(resolution.states),
        );
        if latest
            .as_ref()
            .is_some_and(|snapshot| snapshot.revision == next.revision)
        {
            return Ok(RoundOutcome::Unchanged);
        }
        Ok(RoundOutcome::Published(Arc::new(next)))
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
        snapshot: &Arc<AccountProviderConfigSnapshot>,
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
}

enum RoundOutcome {
    Superseded,
    Unchanged,
    Published(Arc<AccountProviderConfigSnapshot>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::model_config::ModelConfigRules;
    use crate::config::provider_config::{ProviderConfig, ProviderTemplateMap};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FixedConfigSource {
        snapshot: Arc<ProviderConfigSnapshot>,
    }

    impl ProviderSource<Arc<ProviderConfigSnapshot>> for FixedConfigSource {
        fn read(
            &self,
            _cancel: &CancelToken,
        ) -> Result<Arc<ProviderConfigSnapshot>, ProviderConfigError> {
            Ok(self.snapshot.clone())
        }

        fn on_did_change(&self, _listener: ChangeListener) -> Subscription {
            Subscription::noop()
        }
    }

    fn config_source() -> ProviderConfigSource {
        Arc::new(FixedConfigSource {
            snapshot: Arc::new(ProviderConfigSnapshot {
                revision: "c1".to_string(),
                zcode_builtin_revision: "b1".to_string(),
                personal_revision: "p1".to_string(),
                zcode_builtin_providers: ProviderConfigMap::from_entries([(
                    "builtin:zai".to_string(),
                    ProviderConfig::empty(),
                )])
                .expect("unique ids"),
                zcode_builtin_provider_templates: ProviderTemplateMap::empty(),
                personal_providers: ProviderConfigMap::empty(),
                zcode_builtin_model_rules: ModelConfigRules::empty(),
                personal_models: ModelConfigRules::empty(),
                personal_provider_order: None,
            }),
        })
    }

    #[test]
    fn first_read_publishes_the_resolution_and_refresh_reuses_an_equal_revision() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let service = AccountProviderService::new(AccountProviderServiceDependencies {
            config_source: config_source(),
            resolve: Arc::new(
                move |input: &AccountProviderResolveInput, _cancel: &CancelToken| {
                    counter.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(input.config_revision, "b1");
                    Ok(AccountProviderResolution {
                        providers: ProviderConfigMap::empty(),
                        states: AccountProviderStates::new(),
                    })
                },
            ),
        });
        let cancel = CancelToken::new();
        let first = service.read(&cancel).expect("the first read resolves");
        assert_eq!(first.revision, r#"account:["b1",[],{}]"#);
        let again = service.refresh(None, &cancel).expect("a refresh resolves");
        assert_eq!(again.revision, first.revision);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        service.dispose();
        assert_eq!(
            service
                .read(&cancel)
                .expect_err("a disposed service refuses"),
            disposed_error()
        );
    }

    #[test]
    fn a_failed_first_round_fails_closed() {
        let service = AccountProviderService::new(AccountProviderServiceDependencies {
            config_source: config_source(),
            resolve: Arc::new(|_: &AccountProviderResolveInput, _: &CancelToken| {
                Err(ProviderConfigError::Failed("network".to_string()))
            }),
        });
        let errors = Arc::new(AtomicUsize::new(0));
        let seen = errors.clone();
        let _subscription = service.on_did_refresh_error(Arc::new(
            move |event: &AccountProviderServiceRefreshErrorEvent| {
                assert_eq!(event.reasons, ["start"]);
                seen.fetch_add(1, Ordering::SeqCst);
            },
        ));
        let snapshot = service
            .read(&CancelToken::new())
            .expect("the read fails closed");
        assert_eq!(snapshot.based_on_zcode_builtin_revision, "b1");
        assert_eq!(errors.load(Ordering::SeqCst), 1);
    }
}
