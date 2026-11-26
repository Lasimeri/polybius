//! Port of `packages/provider-node/src/provider-registry-runtime.ts`: the configuration plus
//! registry lifecycle shared inside a process.
//!
//! Differences from the TypeScript: the account source is the enum [`AccountSourceOption`], so
//! the `instanceof MutableAccountProviderConfigSource` check is a match; `start` blocks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zc_provider::config_service::{PersonalProviderConfigRepository, ProviderConfigService};
use zc_provider::registry_service::{
    ProviderRegistryService, ProviderRegistryServiceDependencies, RegistryAccountSource,
};
use zc_provider::sources::{
    MutableAccountProviderConfigSource, ProviderSource, Subscription,
    create_fail_closed_account_provider_config_snapshot,
};
use zc_rt::CancelToken;

use crate::provider_config_file_codec::ProviderNodeError;
use crate::provider_config_runtime::{
    CheckListener, NodeProviderConfigRuntime, NodeProviderConfigRuntimeOptions,
};

/// The account source of a registry runtime.
#[derive(Clone)]
pub enum AccountSourceOption {
    /// A mutable source the runtime initializes fail-closed.
    Mutable(Arc<MutableAccountProviderConfigSource>),
    /// Any other source.
    Other(RegistryAccountSource),
}

/// Builds the account source from the configuration service.
pub type CreateAccountSource =
    Arc<dyn Fn(&Arc<ProviderConfigService>) -> AccountSourceOption + Send + Sync>;

/// The options of [`NodeProviderRegistryRuntime`].
#[derive(Clone, Default)]
pub struct NodeProviderRegistryRuntimeOptions {
    /// The configuration runtime options.
    pub config: NodeProviderConfigRuntimeOptions,
    /// The account source.
    pub account_source: Option<AccountSourceOption>,
    /// Builds the account source (wins over `account_source`).
    pub create_account_source: Option<CreateAccountSource>,
}

/// One configuration plus registry lifecycle shared inside a process.
pub struct NodeProviderRegistryRuntime {
    /// The configuration service.
    pub config_service: Arc<ProviderConfigService>,
    /// The registry service.
    pub registry_service: Arc<ProviderRegistryService>,
    config_runtime: NodeProviderConfigRuntime,
    account_source: AccountSourceOption,
    disposed: AtomicBool,
}

impl NodeProviderRegistryRuntime {
    /// A runtime that has not started yet.
    pub fn new(options: NodeProviderRegistryRuntimeOptions) -> Result<Self, ProviderNodeError> {
        let config_runtime = NodeProviderConfigRuntime::new(options.config)?;
        let config_service = config_runtime.config_service.clone();
        let account_source = match (&options.create_account_source, options.account_source) {
            (Some(create), _) => create(&config_service),
            (None, Some(source)) => source,
            (None, None) => {
                AccountSourceOption::Mutable(Arc::new(MutableAccountProviderConfigSource::new()))
            }
        };
        let account: RegistryAccountSource = match &account_source {
            AccountSourceOption::Mutable(source) => source.clone(),
            AccountSourceOption::Other(source) => source.clone(),
        };
        let registry_service = Arc::new(ProviderRegistryService::new(
            ProviderRegistryServiceDependencies {
                config_source: config_service.clone(),
                account_source: account,
                resolver: None,
            },
        ));
        Ok(NodeProviderRegistryRuntime {
            config_service,
            registry_service,
            config_runtime,
            account_source,
            disposed: AtomicBool::new(false),
        })
    }

    /// Starts the configuration runtime, initializes a mutable account source fail-closed and
    /// starts the registry.
    pub fn start(&self, cancel: &CancelToken) -> Result<(), ProviderNodeError> {
        self.assert_not_disposed()?;
        self.config_runtime.start(cancel)?;
        if let AccountSourceOption::Mutable(source) = &self.account_source {
            let account = source.read(cancel)?;
            if account.based_on_zcode_builtin_revision == "uninitialized" {
                let config = self.config_service.read(cancel)?;
                source.replace(
                    create_fail_closed_account_provider_config_snapshot(&config),
                    Some("initial-fail-closed"),
                );
            }
        }
        Ok(self.registry_service.start(cancel)?)
    }

    /// The personal repository.
    pub fn personal_repository(&self) -> Arc<dyn PersonalProviderConfigRepository> {
        self.config_runtime.personal_repository()
    }

    /// Adds a check to the periodic Built-in round.
    pub fn on_did_check_zcode_builtin(&self, listener: CheckListener) -> Subscription {
        self.config_runtime.on_did_check_zcode_builtin(listener)
    }

    /// Disposes the registry and the configuration runtime.
    pub fn dispose(&self) {
        if self.disposed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.registry_service.dispose();
        self.config_runtime.dispose();
    }

    fn assert_not_disposed(&self) -> Result<(), ProviderNodeError> {
        if self.disposed.load(Ordering::SeqCst) {
            Err(ProviderNodeError::failed(
                "NodeProviderRegistryRuntime 已 dispose",
            ))
        } else {
            Ok(())
        }
    }
}

/// `createNodeProviderRegistryRuntime(options)`.
pub fn create_node_provider_registry_runtime(
    options: NodeProviderRegistryRuntimeOptions,
) -> Result<NodeProviderRegistryRuntime, ProviderNodeError> {
    NodeProviderRegistryRuntime::new(options)
}
