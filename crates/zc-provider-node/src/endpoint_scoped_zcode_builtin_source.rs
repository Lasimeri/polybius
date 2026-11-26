//! Port of `packages/provider-node/src/endpoint-scoped-zcode-builtin-source.ts`: the Built-in
//! source whose active/LKG cache and refresh control follow the environment's ZCode control
//! plane endpoint.
//!
//! Differences from the TypeScript: methods block and take a cancel token; concurrent callers
//! of the endpoint resolution are serialized by a mutex (the TypeScript shares one in-flight
//! promise; both resolve the same current source).

use std::sync::{Arc, Mutex, MutexGuard};

use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::ProviderConfigLayerSnapshot;
use zc_provider::sources::{ChangeListener, Listeners, ProviderSource, Subscription};
use zc_rt::CancelToken;

use crate::provider_config_file_codec::ProviderNodeError;
use crate::zcode_builtin_cache_paths::{
    ZCodeBuiltinCachePathOptions, normalize_zcode_builtin_endpoint_origin,
    resolve_zcode_builtin_cache_paths,
};
use crate::zcode_builtin_provider_config_source::{
    NodeZCodeBuiltinProviderConfigSource, NodeZCodeBuiltinProviderConfigSourceOptions,
};
use crate::zcode_builtin_remote_synchronizer::{
    FetchRelease, RefreshResultListener, ZCodeBuiltinRefreshResult, ZCodeBuiltinRemoteSynchronizer,
    ZCodeBuiltinRemoteSynchronizerOptions, ZCodeBuiltinRemoteSynchronizerSettings,
};

/// Resolves the environment's endpoint origin.
pub type ResolveEndpointOrigin =
    Arc<dyn Fn(&CancelToken) -> Result<String, ProviderNodeError> + Send + Sync>;

/// The options of [`EndpointScopedZCodeBuiltinSource`].
#[derive(Clone)]
pub struct EndpointScopedZCodeBuiltinSourceOptions {
    /// The bundled release.
    pub bundled_file_path: String,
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

struct CurrentEndpointSource {
    active_file_path: String,
    source: Arc<NodeZCodeBuiltinProviderConfigSource>,
    synchronizer: Arc<ZCodeBuiltinRemoteSynchronizer>,
    source_subscription: Mutex<Option<Subscription>>,
}

impl CurrentEndpointSource {
    fn dispose(&self) {
        let subscription = self
            .source_subscription
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(subscription) = subscription {
            subscription.unsubscribe();
        }
        self.synchronizer.dispose();
        self.source.dispose();
    }
}

#[derive(Default)]
struct State {
    current: Option<Arc<CurrentEndpointSource>>,
    disposed: bool,
}

/// Lets the environment's ZCode control plane endpoint decide both the active/LKG path and the
/// refresh control path. Switching the endpoint only replaces the current source; the cache of
/// the previous endpoint is never read.
pub struct EndpointScopedZCodeBuiltinSource {
    options: EndpointScopedZCodeBuiltinSourceOptions,
    listeners: Listeners<str>,
    ensure: Mutex<()>,
    state: Mutex<State>,
}

fn disposed_error() -> ProviderNodeError {
    ProviderNodeError::failed("EndpointScopedZCodeBuiltinSource 已 dispose")
}

impl EndpointScopedZCodeBuiltinSource {
    /// A source that resolves its endpoint on first use.
    pub fn new(options: EndpointScopedZCodeBuiltinSourceOptions) -> Self {
        EndpointScopedZCodeBuiltinSource {
            options,
            listeners: Listeners::new(),
            ensure: Mutex::new(()),
            state: Mutex::new(State::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn assert_not_disposed(&self) -> Result<(), ProviderNodeError> {
        if self.lock().disposed {
            Err(disposed_error())
        } else {
            Ok(())
        }
    }

    /// Refreshes the current endpoint's release.
    pub fn refresh(
        &self,
        force: bool,
        cancel: &CancelToken,
    ) -> Result<ZCodeBuiltinRefreshResult, ProviderNodeError> {
        let current = self.ensure_current(cancel)?;
        current.synchronizer.refresh(force, cancel)
    }

    /// The materialized active configuration path of the environment's current endpoint.
    pub fn resolve_active_file_path(
        &self,
        cancel: &CancelToken,
    ) -> Result<String, ProviderNodeError> {
        Ok(self.ensure_current(cancel)?.active_file_path.clone())
    }

    /// Disposes the current source and drops the listeners.
    pub fn dispose(&self) {
        let current = {
            let mut state = self.lock();
            if state.disposed {
                return;
            }
            state.disposed = true;
            state.current.take()
        };
        if let Some(current) = current {
            current.dispose();
        }
        self.listeners.clear();
    }

    fn ensure_current(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<CurrentEndpointSource>, ProviderNodeError> {
        self.assert_not_disposed()?;
        let _serialized = self
            .ensure
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.resolve_current(cancel)
    }

    fn resolve_current(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<CurrentEndpointSource>, ProviderNodeError> {
        let endpoint_origin =
            normalize_zcode_builtin_endpoint_origin(&(self.options.resolve_endpoint_origin)(
                cancel,
            )?)
            .map_err(ProviderNodeError::failed)?;
        let paths = resolve_zcode_builtin_cache_paths(&ZCodeBuiltinCachePathOptions {
            environment_config_root: self.options.environment_config_root.clone(),
            platform: self.options.platform.clone(),
            app_version: self.options.app_version.clone(),
            zcode_endpoint_origin: endpoint_origin,
        })
        .map_err(ProviderNodeError::failed)?;
        if let Some(current) = self
            .lock()
            .current
            .as_ref()
            .filter(|current| current.active_file_path == paths.active_file_path)
        {
            return Ok(current.clone());
        }

        let source = Arc::new(NodeZCodeBuiltinProviderConfigSource::new(
            NodeZCodeBuiltinProviderConfigSourceOptions {
                bundled_file_path: self.options.bundled_file_path.clone(),
                active_file_path: Some(paths.active_file_path.clone()),
                watch: self.options.watch,
            },
        )?);
        let listeners = self.listeners.clone();
        let source_subscription = source.on_did_change(Arc::new(move |reason: &str| {
            listeners.emit(reason);
        }));
        let resolve_origin = self.options.resolve_endpoint_origin.clone();
        let synchronizer = Arc::new(ZCodeBuiltinRemoteSynchronizer::new(
            ZCodeBuiltinRemoteSynchronizerOptions {
                source: source.clone(),
                settings: ZCodeBuiltinRemoteSynchronizerSettings {
                    control_file_path: paths.control_file_path.clone(),
                    resolve_endpoint_key: Arc::new(move |cancel: &CancelToken| {
                        normalize_zcode_builtin_endpoint_origin(&resolve_origin(cancel)?)
                            .map_err(ProviderNodeError::failed)
                    }),
                    fetch_release: self.options.fetch_release.clone(),
                    on_refresh_result: self.options.on_refresh_result.clone(),
                    now: None,
                    success_interval_ms: None,
                    lease_duration_ms: None,
                    failure_base_delay_ms: None,
                    failure_max_delay_ms: None,
                },
            },
        ));
        let current = Arc::new(CurrentEndpointSource {
            active_file_path: paths.active_file_path,
            source,
            synchronizer,
            source_subscription: Mutex::new(Some(source_subscription)),
        });
        if let Err(error) = current
            .source
            .read(cancel)
            .map_err(ProviderNodeError::from)
            .and_then(|_| self.assert_not_disposed())
        {
            current.dispose();
            return Err(error);
        }

        let previous = self.lock().current.replace(current.clone());
        if let Some(previous) = previous {
            previous.dispose();
            if !self.lock().disposed {
                self.listeners.emit("endpoint-changed");
            }
        }
        Ok(current)
    }
}

impl ProviderSource<Arc<ProviderConfigLayerSnapshot>> for EndpointScopedZCodeBuiltinSource {
    fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let current = self.ensure_current(cancel)?;
        current.source.read(cancel)
    }

    fn on_did_change(&self, listener: ChangeListener) -> Subscription {
        if self.lock().disposed {
            return Subscription::noop();
        }
        self.listeners.add(listener)
    }
}
