//! Port of `packages/provider-node/src/provider-config-runtime.ts`: the process-wide runtime
//! boundary of the ZCode Built-in and personal configuration.
//!
//! Differences from the TypeScript:
//! - The two Built-in source classes are the enum [`ZCodeBuiltinSource`] (the `instanceof`
//!   checks are matches).
//! - `start` blocks; a second call after a successful start returns at once, a failed start can
//!   be retried (the TypeScript caches the promise and forgets it on failure).
//! - The 60 s `setInterval` and the first background check run on one thread
//!   (`zc_rt::registry`, named `provider-config-check`); the checks of one round run one after the
//!   other (the TypeScript `Promise.allSettled` waits for all of them as well) and a round never
//!   overlaps the previous one.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use zc_provider::config_service::{
    PersonalProviderConfigRepository, ProviderConfigLayerSnapshot, ProviderConfigLayerSource,
    ProviderConfigLayerUpdate, ProviderConfigService, ProviderConfigServiceDependencies,
};
use zc_provider::sources::{ProviderSource, Subscription};
use zc_rt::{CancelReason, CancelToken};

use crate::endpoint_scoped_zcode_builtin_source::{
    EndpointScopedZCodeBuiltinSource, EndpointScopedZCodeBuiltinSourceOptions,
    ResolveEndpointOrigin,
};
use crate::personal_provider_config_repository::{
    NodePersonalProviderConfigRepository, NodePersonalProviderConfigRepositoryOptions,
    PollingIntervalMs, RecoveryListener,
};
use crate::provider_config_file_codec::ProviderNodeError;
use crate::retired_zhipu_provider_migration::create_retired_zhipu_provider_migration_update;
use crate::zcode_builtin_provider_config_source::{
    NodeZCodeBuiltinProviderConfigSource, NodeZCodeBuiltinProviderConfigSourceOptions,
};
use crate::zcode_builtin_remote_synchronizer::{
    FetchRelease, RefreshResultListener, ZCodeBuiltinRefreshResult, ZCodeBuiltinRemoteSynchronizer,
    ZCodeBuiltinRemoteSynchronizerOptions, ZCodeBuiltinRemoteSynchronizerSettings,
};

/// The endpoint-scoped Built-in options without the bundled path.
#[derive(Clone)]
pub struct ZCodeBuiltinEnvironmentOptions {
    /// The root of the environment's configuration directory.
    pub environment_config_root: String,
    /// The client platform.
    pub platform: String,
    /// The app version.
    pub app_version: String,
    /// Resolves the endpoint origin.
    pub resolve_endpoint_origin: ResolveEndpointOrigin,
    /// Downloads a release.
    pub fetch_release: FetchRelease,
    /// Receives refresh reports.
    pub on_refresh_result: Option<RefreshResultListener>,
    /// Watch the cache.
    pub watch: Option<bool>,
}

/// Imports a legacy personal configuration from the Built-in layer.
pub type ImportLegacyFromBuiltin = Arc<
    dyn Fn(
            &ProviderConfigLayerSnapshot,
            &CancelToken,
        ) -> Result<Option<ProviderConfigLayerUpdate>, ProviderNodeError>
        + Send
        + Sync,
>;

/// Observes an error.
pub type ErrorListener = Arc<dyn Fn(&ProviderNodeError) + Send + Sync>;

/// A check that runs with every background round.
pub type CheckListener = Arc<dyn Fn(&CancelToken) -> Result<(), ProviderNodeError> + Send + Sync>;

/// The options of [`NodeProviderConfigRuntime`].
#[derive(Clone, Default)]
pub struct NodeProviderConfigRuntimeOptions {
    /// The bundled Built-in release.
    pub zcode_builtin_file_path: String,
    /// The active/LKG cache of the Built-in release.
    pub zcode_builtin_active_file_path: Option<String>,
    /// The remote refresh of the Built-in release.
    pub zcode_builtin_remote: Option<ZCodeBuiltinRemoteSynchronizerSettings>,
    /// The endpoint-scoped Built-in source.
    pub zcode_builtin_environment: Option<ZCodeBuiltinEnvironmentOptions>,
    /// Observes a failed background refresh.
    pub on_zcode_builtin_refresh_error: Option<ErrorListener>,
    /// Observes a recovered invalid personal file.
    pub on_personal_config_recovery: Option<RecoveryListener>,
    /// Observes a failing personal file poll.
    pub on_personal_config_polling_error: Option<ErrorListener>,
    /// The personal file.
    pub personal_file_path: String,
    /// The personal polling interval.
    pub personal_polling_interval_ms: Option<PollingIntervalMs>,
    /// Observes a failed retired-provider migration.
    pub on_retired_provider_migration_error: Option<ErrorListener>,
    /// Imports a legacy personal configuration.
    pub import_legacy: Option<ImportLegacyFromBuiltin>,
    /// Watch the Built-in cache.
    pub watch: Option<bool>,
}

/// The Built-in source of a runtime.
#[derive(Clone)]
pub enum ZCodeBuiltinSource {
    /// One fixed active path.
    Node(Arc<NodeZCodeBuiltinProviderConfigSource>),
    /// The active path follows the environment endpoint.
    EndpointScoped(Arc<EndpointScopedZCodeBuiltinSource>),
}

impl ZCodeBuiltinSource {
    fn as_source(&self) -> ProviderConfigLayerSource {
        match self {
            ZCodeBuiltinSource::Node(source) => source.clone(),
            ZCodeBuiltinSource::EndpointScoped(source) => source.clone(),
        }
    }

    fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderNodeError> {
        Ok(self.as_source().read(cancel)?)
    }

    fn dispose(&self) {
        match self {
            ZCodeBuiltinSource::Node(source) => source.dispose(),
            ZCodeBuiltinSource::EndpointScoped(source) => source.dispose(),
        }
    }
}

struct Inner {
    zcode_builtin_source: ZCodeBuiltinSource,
    remote_synchronizer: Option<Arc<ZCodeBuiltinRemoteSynchronizer>>,
    on_remote_refresh_error: Option<ErrorListener>,
    check_listeners: Mutex<Vec<(u64, CheckListener)>>,
    next_listener_id: AtomicU64,
    check_in_flight: Mutex<()>,
    disposed: AtomicBool,
    cancel: CancelToken,
}

/// Assembles one ZCode Built-in / personal configuration runtime boundary shared inside a
/// process.
pub struct NodeProviderConfigRuntime {
    /// The configuration service.
    pub config_service: Arc<ProviderConfigService>,
    inner: Arc<Inner>,
    personal_repository: Arc<NodePersonalProviderConfigRepository>,
    on_retired_provider_migration_error: Option<ErrorListener>,
    started: Mutex<bool>,
}

impl NodeProviderConfigRuntime {
    /// A runtime; fails when a path is blank.
    pub fn new(options: NodeProviderConfigRuntimeOptions) -> Result<Self, ProviderNodeError> {
        let zcode_builtin_source = match &options.zcode_builtin_environment {
            Some(environment) => ZCodeBuiltinSource::EndpointScoped(Arc::new(
                EndpointScopedZCodeBuiltinSource::new(EndpointScopedZCodeBuiltinSourceOptions {
                    bundled_file_path: options.zcode_builtin_file_path.clone(),
                    environment_config_root: environment.environment_config_root.clone(),
                    platform: environment.platform.clone(),
                    app_version: environment.app_version.clone(),
                    resolve_endpoint_origin: environment.resolve_endpoint_origin.clone(),
                    fetch_release: environment.fetch_release.clone(),
                    on_refresh_result: environment.on_refresh_result.clone(),
                    watch: environment.watch,
                }),
            )),
            None => ZCodeBuiltinSource::Node(Arc::new(NodeZCodeBuiltinProviderConfigSource::new(
                NodeZCodeBuiltinProviderConfigSourceOptions {
                    bundled_file_path: options.zcode_builtin_file_path.clone(),
                    active_file_path: options.zcode_builtin_active_file_path.clone(),
                    watch: options.watch,
                },
            )?)),
        };
        let remote_synchronizer = match (&options.zcode_builtin_remote, &zcode_builtin_source) {
            (Some(settings), ZCodeBuiltinSource::Node(source)) => Some(Arc::new(
                ZCodeBuiltinRemoteSynchronizer::new(ZCodeBuiltinRemoteSynchronizerOptions {
                    source: source.clone(),
                    settings: settings.clone(),
                }),
            )),
            _ => None,
        };
        let import_legacy = options.import_legacy.clone().map(|import_legacy| {
            let source = zcode_builtin_source.clone();
            let import: crate::personal_provider_config_repository::ImportLegacy =
                Arc::new(
                    move |cancel: &CancelToken| -> Result<Option<ProviderConfigLayerUpdate>, ProviderNodeError> {
                        let builtin = source.read(cancel)?;
                        import_legacy(&builtin, cancel)
                    },
                );
            import
        });
        let personal_repository = Arc::new(NodePersonalProviderConfigRepository::new(
            NodePersonalProviderConfigRepositoryOptions {
                file_path: options.personal_file_path.clone(),
                import_legacy,
                on_recovery: options.on_personal_config_recovery.clone(),
                on_polling_error: options.on_personal_config_polling_error.clone(),
                polling_interval_ms: options.personal_polling_interval_ms,
            },
        )?);
        let config_service = Arc::new(ProviderConfigService::new(
            ProviderConfigServiceDependencies {
                zcode_builtin_source: zcode_builtin_source.as_source(),
                personal_repository: personal_repository.clone(),
            },
        ));
        Ok(NodeProviderConfigRuntime {
            config_service,
            inner: Arc::new(Inner {
                zcode_builtin_source,
                remote_synchronizer,
                on_remote_refresh_error: options.on_zcode_builtin_refresh_error.clone(),
                check_listeners: Mutex::new(Vec::new()),
                next_listener_id: AtomicU64::new(0),
                check_in_flight: Mutex::new(()),
                disposed: AtomicBool::new(false),
                cancel: CancelToken::new(),
            }),
            personal_repository,
            on_retired_provider_migration_error: options
                .on_retired_provider_migration_error
                .clone(),
            started: Mutex::new(false),
        })
    }

    /// The active path of the Built-in release.
    pub fn resolve_zcode_builtin_active_file_path(
        &self,
        cancel: &CancelToken,
    ) -> Result<String, ProviderNodeError> {
        match &self.inner.zcode_builtin_source {
            ZCodeBuiltinSource::Node(source) => Ok(source.active_file_path().to_string()),
            ZCodeBuiltinSource::EndpointScoped(source) => source.resolve_active_file_path(cancel),
        }
    }

    /// The personal repository.
    pub fn personal_repository(&self) -> Arc<dyn PersonalProviderConfigRepository> {
        self.personal_repository.clone()
    }

    /// Recovers dependencies that are not aligned within the environment's periodic check,
    /// regardless of the download TTL or failures.
    pub fn on_did_check_zcode_builtin(&self, listener: CheckListener) -> Subscription {
        let id = self.inner.next_listener_id.fetch_add(1, Ordering::SeqCst);
        self.inner
            .check_listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((id, listener));
        let weak: Weak<Inner> = Arc::downgrade(&self.inner);
        Subscription::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner
                    .check_listeners
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .retain(|(existing, _)| *existing != id);
            }
        })
    }

    /// Reads the configuration once, reconciles retired providers and starts the background
    /// checks.
    pub fn start(&self, cancel: &CancelToken) -> Result<(), ProviderNodeError> {
        if self.inner.disposed.load(Ordering::SeqCst) {
            return Err(ProviderNodeError::failed(
                "NodeProviderConfigRuntime 已 dispose",
            ));
        }
        let mut started = self.lock_started();
        if *started {
            return Ok(());
        }
        self.config_service.read(cancel)?;
        self.retire_zhipu_provider_residue(cancel);
        *started = true;
        drop(started);
        if self.inner.disposed.load(Ordering::SeqCst) {
            return Ok(());
        }
        // A managed worker has neither a download configuration nor a recovery owner and gets
        // no periodic task.
        let periodic = self.inner.remote_synchronizer.is_some()
            || matches!(
                self.inner.zcode_builtin_source,
                ZCodeBuiltinSource::EndpointScoped(_)
            )
            || !self
                .inner
                .check_listeners
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .is_empty();
        let inner = self.inner.clone();
        drop(zc_rt::registry::spawn("provider-config-check", move || {
            inner.check_background();
            if !periodic {
                return;
            }
            while !inner.cancel.wait(Duration::from_secs(60)) {
                inner.check_background();
            }
        }));
        Ok(())
    }

    fn lock_started(&self) -> MutexGuard<'_, bool> {
        self.started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Refreshes the Built-in release from the remote side.
    pub fn refresh_zcode_builtin(
        &self,
        force: bool,
        cancel: &CancelToken,
    ) -> Result<ZCodeBuiltinRefreshResult, ProviderNodeError> {
        self.inner.refresh_zcode_builtin(force, cancel)
    }

    /// The one-time de-Zhipu reconciliation: removes the personal entries that point at retired
    /// `account:*` providers and moves the default selection to the api-key standard preset of
    /// the same family.
    ///
    /// It hangs on the configuration runtime's start boundary rather than the UI: desktop, CLI
    /// and server share this one owner of the personal repository, and the UI would leave the gap
    /// "only the renderer migrates". Writes must go through `personal_repository.update()`,
    /// which owns the file lock and the change notification.
    fn retire_zhipu_provider_residue(&self, cancel: &CancelToken) {
        if self.inner.disposed.load(Ordering::SeqCst) {
            return;
        }
        let outcome = (|| -> Result<(), ProviderNodeError> {
            let zcode_builtin = self.inner.zcode_builtin_source.read(cancel)?;
            // A dry run on the current snapshot first: most starts return here without file IO
            // or change notification.
            let current = self.personal_repository.read(cancel)?;
            if create_retired_zhipu_provider_migration_update(&current, &zcode_builtin).is_none() {
                return Ok(());
            }
            // The real write decides again from the snapshot inside the lock, so a decision
            // taken before the lock cannot overwrite another writer.
            self.personal_repository.update(
                &mut |current| {
                    Ok(
                        create_retired_zhipu_provider_migration_update(current, &zcode_builtin)
                            .unwrap_or_else(|| ProviderConfigLayerUpdate {
                                providers: current.providers.clone(),
                                provider_templates: current.provider_templates.clone(),
                                models: current.models.clone(),
                                provider_order: current.provider_order.clone(),
                                default_model_selection: current.default_model_selection.clone(),
                            }),
                    )
                },
                cancel,
            )?;
            Ok(())
        })();
        // A failed migration must not block the start: the data still loads, a dangling entry is
        // only unusable, not illegal. The migration is idempotent and the next start retries.
        if let Err(error) = outcome
            && let Some(listener) = &self.on_retired_provider_migration_error
        {
            listener(&error);
        }
    }

    /// Stops the checks and disposes every owned part.
    pub fn dispose(&self) {
        if self.inner.disposed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.inner.cancel.cancel(CancelReason::Other(
            "NodeProviderConfigRuntime 已 dispose".to_string(),
        ));
        self.inner
            .check_listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        if let Some(synchronizer) = &self.inner.remote_synchronizer {
            synchronizer.dispose();
        }
        self.config_service.dispose();
        self.personal_repository.dispose();
        self.inner.zcode_builtin_source.dispose();
    }
}

impl Inner {
    fn refresh_zcode_builtin(
        &self,
        force: bool,
        cancel: &CancelToken,
    ) -> Result<ZCodeBuiltinRefreshResult, ProviderNodeError> {
        if self.disposed.load(Ordering::SeqCst) {
            return Ok(ZCodeBuiltinRefreshResult::Disposed);
        }
        match (&self.zcode_builtin_source, &self.remote_synchronizer) {
            (ZCodeBuiltinSource::EndpointScoped(source), _) => source.refresh(force, cancel),
            (ZCodeBuiltinSource::Node(_), Some(synchronizer)) => {
                synchronizer.refresh(force, cancel)
            }
            (ZCodeBuiltinSource::Node(_), None) => Ok(ZCodeBuiltinRefreshResult::Skipped),
        }
    }

    fn check_background(&self) {
        if self.disposed.load(Ordering::SeqCst) {
            return;
        }
        let Ok(_round) = self.check_in_flight.try_lock() else {
            return;
        };
        let listeners: Vec<CheckListener> = self
            .check_listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        let mut failures: Vec<ProviderNodeError> = Vec::new();
        if let Err(error) = self.refresh_zcode_builtin(false, &self.cancel) {
            failures.push(error);
        }
        for listener in listeners {
            if let Err(error) = listener(&self.cancel) {
                failures.push(error);
            }
        }
        if self.disposed.load(Ordering::SeqCst) {
            return;
        }
        if let Some(on_error) = &self.on_remote_refresh_error {
            for failure in &failures {
                on_error(failure);
            }
        }
    }
}

/// `createNodeProviderConfigRuntime(options)`.
pub fn create_node_provider_config_runtime(
    options: NodeProviderConfigRuntimeOptions,
) -> Result<NodeProviderConfigRuntime, ProviderNodeError> {
    NodeProviderConfigRuntime::new(options)
}
