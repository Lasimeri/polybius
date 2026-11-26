//! Port of `packages/provider/src/sources.ts`: the configuration sources of the provider
//! registry and the mutable source of the account provider overlay.
//!
//! Differences from the TypeScript:
//! - `ProviderSource<T>` is a blocking trait: `read(cancel)` returns the snapshot,
//!   `on_did_change(listener)` returns a [`Subscription`] whose `unsubscribe()` is the returned
//!   `() => void`.
//! - The `Set<listener>` of every observable class is [`Listeners`]: listeners are called outside
//!   the lock, in subscription order.
//! - `Object.freeze` is ownership: snapshots are plain structs, shared as `Arc` by the source.

use std::sync::{Arc, Mutex, Weak};

use serde_json::Value;
use zc_rt::CancelToken;

use crate::account_provider_state::AccountProviderStates;
use crate::config::model_config::ModelConfigRules;
use crate::config::provider_config::{
    ProviderAccessConfig, ProviderConfig, ProviderConfigMap, ProviderTemplateMap,
    ZhipuAccountAccessConfig, ZhipuAccountAccessConfigInput,
};
use crate::config::schema_validation::ProviderConfigError;

/// A change listener; the argument is the reason of the change.
pub type ChangeListener = Arc<dyn Fn(&str) + Send + Sync>;

type ListenerFn<E> = Arc<dyn Fn(&E) + Send + Sync>;

type ListenerList<E> = Mutex<Vec<(u64, ListenerFn<E>)>>;

struct ListenersInner<E: ?Sized> {
    next_id: Mutex<u64>,
    list: ListenerList<E>,
}

/// The listeners of an observable (`new Set<(event) => void>()`).
pub struct Listeners<E: ?Sized + 'static> {
    inner: Arc<ListenersInner<E>>,
}

impl<E: ?Sized + 'static> Clone for Listeners<E> {
    /// Another handle to the same set of listeners.
    fn clone(&self) -> Self {
        Listeners {
            inner: self.inner.clone(),
        }
    }
}

impl<E: ?Sized + 'static> Default for Listeners<E> {
    fn default() -> Self {
        Listeners {
            inner: Arc::new(ListenersInner {
                next_id: Mutex::new(0),
                list: Mutex::new(Vec::new()),
            }),
        }
    }
}

impl<E: ?Sized + 'static> Listeners<E> {
    /// No listener.
    pub fn new() -> Self {
        Listeners::default()
    }

    /// Adds a listener (`set.add`); the subscription removes it (`set.delete`).
    pub fn add(&self, listener: Arc<dyn Fn(&E) + Send + Sync>) -> Subscription {
        let id = {
            let mut next = self
                .inner
                .next_id
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *next += 1;
            *next
        };
        self.inner
            .list
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((id, listener));
        let weak: Weak<ListenersInner<E>> = Arc::downgrade(&self.inner);
        Subscription::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner
                    .list
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .retain(|(existing, _)| *existing != id);
            }
        })
    }

    /// Calls every listener with `event`, outside the lock.
    pub fn emit(&self, event: &E) {
        let listeners: Vec<ListenerFn<E>> = self
            .inner
            .list
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(event);
        }
    }

    /// Removes every listener (`set.clear()`).
    pub fn clear(&self) {
        self.inner
            .list
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    /// The number of listeners.
    pub fn len(&self) -> usize {
        self.inner
            .list
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// True when nobody listens.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The handle a subscription returns; `unsubscribe` is the TypeScript `() => void`. Dropping it
/// without calling `unsubscribe` keeps the listener, as forgetting the function does.
pub struct Subscription {
    unsubscribe: Option<Box<dyn FnOnce() + Send>>,
}

impl Subscription {
    /// A subscription that runs `unsubscribe` once.
    pub fn new(unsubscribe: impl FnOnce() + Send + 'static) -> Self {
        Subscription {
            unsubscribe: Some(Box::new(unsubscribe)),
        }
    }

    /// A subscription with nothing to undo.
    pub fn noop() -> Self {
        Subscription { unsubscribe: None }
    }

    /// Removes the listener.
    pub fn unsubscribe(mut self) {
        if let Some(unsubscribe) = self.unsubscribe.take() {
            unsubscribe();
        }
    }
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription")
            .field("active", &self.unsubscribe.is_some())
            .finish()
    }
}

/// A source of configuration snapshots.
pub trait ProviderSource<TSnapshot>: Send + Sync {
    /// The current snapshot.
    fn read(&self, cancel: &CancelToken) -> Result<TSnapshot, ProviderConfigError>;

    /// Calls `listener` with a reason after every change.
    fn on_did_change(&self, listener: ChangeListener) -> Subscription;
}

/// The Built-in and personal configuration layers.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfigSnapshot {
    /// The combined revision.
    pub revision: String,
    /// The revision of the Built-in layer.
    pub zcode_builtin_revision: String,
    /// The revision of the personal layer.
    pub personal_revision: String,
    /// The Built-in providers.
    pub zcode_builtin_providers: ProviderConfigMap,
    /// The Built-in templates.
    pub zcode_builtin_provider_templates: ProviderTemplateMap,
    /// The personal providers.
    pub personal_providers: ProviderConfigMap,
    /// The Built-in model rules.
    pub zcode_builtin_model_rules: ModelConfigRules,
    /// The personal model rules.
    pub personal_models: ModelConfigRules,
    /// The user's provider order.
    pub personal_provider_order: Option<Vec<String>>,
}

/// The account overlay layer.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountProviderConfigSnapshot {
    /// The revision of the overlay.
    pub revision: String,
    /// The Built-in revision the overlay was derived from.
    pub based_on_zcode_builtin_revision: String,
    /// The account provider overlays.
    pub providers: ProviderConfigMap,
    /// The live account states.
    pub states: Option<AccountProviderStates>,
}

/// Before the first account facts arrive, a publishable fail-closed overlay is derived from the
/// current Built-in configuration.
pub fn create_fail_closed_account_provider_config_snapshot(
    config: &ProviderConfigSnapshot,
) -> AccountProviderConfigSnapshot {
    let unentitled: Vec<(String, ProviderConfig)> = config
        .zcode_builtin_providers
        .entries()
        .into_iter()
        .filter(|(_, provider)| provider.zhipu_account_access().is_some())
        .map(|(provider_id, _)| {
            let access = ZhipuAccountAccessConfig::new(ZhipuAccountAccessConfigInput {
                entitled: zc_json::Maybe::Value(false),
                ..ZhipuAccountAccessConfigInput::default()
            });
            (
                provider_id,
                ProviderConfig {
                    access: zc_json::Maybe::Value(ProviderAccessConfig::ZhipuAccount(access)),
                    ..ProviderConfig::empty()
                },
            )
        })
        .collect();
    let providers =
        ProviderConfigMap::from_entries(unentitled).expect("the ids of a provider map are unique");
    create_account_provider_config_snapshot(&config.zcode_builtin_revision, providers, None)
}

/// An account snapshot whose revision is derived from its whole content.
pub fn create_account_provider_config_snapshot(
    based_on_zcode_builtin_revision: &str,
    providers: ProviderConfigMap,
    states: Option<AccountProviderStates>,
) -> AccountProviderConfigSnapshot {
    let identity = Value::Array(vec![
        Value::String(based_on_zcode_builtin_revision.to_string()),
        serde_json::to_value(providers.to_json()).expect("provider rules serialize to JSON"),
        match &states {
            Some(states) => serde_json::to_value(states).expect("account states serialize to JSON"),
            None => Value::Null,
        },
    ]);
    AccountProviderConfigSnapshot {
        revision: format!("account:{}", zc_json::stringify::to_string(&identity)),
        based_on_zcode_builtin_revision: based_on_zcode_builtin_revision.to_string(),
        providers,
        states,
    }
}

fn empty_account_provider_config_snapshot() -> AccountProviderConfigSnapshot {
    AccountProviderConfigSnapshot {
        revision: "empty-account-config-v1".to_string(),
        based_on_zcode_builtin_revision: "uninitialized".to_string(),
        providers: ProviderConfigMap::empty(),
        states: None,
    }
}

/// The account provider scope, updated by the adapters around the process.
///
/// The source only keeps the third provider configuration overlay layer projected from the
/// account state. `models` is an account entitlement constraint; tokens, API keys, headers and
/// the account identity must never be written into the configuration.
pub struct MutableAccountProviderConfigSource {
    listeners: Listeners<str>,
    snapshot: Mutex<Arc<AccountProviderConfigSnapshot>>,
}

impl Default for MutableAccountProviderConfigSource {
    fn default() -> Self {
        MutableAccountProviderConfigSource {
            listeners: Listeners::new(),
            snapshot: Mutex::new(Arc::new(empty_account_provider_config_snapshot())),
        }
    }
}

impl MutableAccountProviderConfigSource {
    /// A source holding the empty snapshot.
    pub fn new() -> Self {
        MutableAccountProviderConfigSource::default()
    }

    /// Replaces the snapshot; `false` when the revision is unchanged. `reason` defaults to
    /// `"replace"`.
    pub fn replace(&self, snapshot: AccountProviderConfigSnapshot, reason: Option<&str>) -> bool {
        {
            let mut current = self
                .snapshot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if snapshot.revision == current.revision {
                return false;
            }
            *current = Arc::new(snapshot);
        }
        self.listeners.emit(reason.unwrap_or("replace"));
        true
    }
}

impl ProviderSource<Arc<AccountProviderConfigSnapshot>> for MutableAccountProviderConfigSource {
    fn read(
        &self,
        _cancel: &CancelToken,
    ) -> Result<Arc<AccountProviderConfigSnapshot>, ProviderConfigError> {
        Ok(self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone())
    }

    fn on_did_change(&self, listener: ChangeListener) -> Subscription {
        self.listeners.add(listener)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn replace_notifies_only_on_a_new_revision() {
        let source = MutableAccountProviderConfigSource::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let subscription = source.on_did_change(Arc::new(move |reason: &str| {
            assert_eq!(reason, "replace");
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        let snapshot =
            create_account_provider_config_snapshot("r1", ProviderConfigMap::empty(), None);
        assert_eq!(snapshot.revision, r#"account:["r1",[],null]"#);
        assert!(source.replace(snapshot.clone(), None));
        assert!(!source.replace(snapshot, None));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        subscription.unsubscribe();
        let next = create_account_provider_config_snapshot("r2", ProviderConfigMap::empty(), None);
        assert!(source.replace(next, None));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let read = source
            .read(&CancelToken::new())
            .expect("reading never fails");
        assert_eq!(read.based_on_zcode_builtin_revision, "r2");
    }
}
