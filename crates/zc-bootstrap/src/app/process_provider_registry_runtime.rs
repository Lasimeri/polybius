//! Port of `apps/zcode-cli/packages/bootstrap/src/app/process-provider-registry-runtime.ts`
//! (217 lines): the process-wide provider registry runtime of a CLI process (the ZCode Built-in
//! release, the personal provider file, the legacy CLI user file imported once, the configured
//! default model selection).
//!
//! Differences from the TypeScript (standing decisions of the port):
//! - The standalone account (Z.ai / Zhipu / BigModel login: `createSharedZCodeCredentialStore`,
//!   `AccountProviderService`, `readStandaloneAccountProviderConfigSnapshot`,
//!   `createStandaloneProviderRuntimeHeadersPort`, the credential subscription and the
//!   built-in recovery check) is not ported: the account source is always the mutable source the
//!   registry initializes fail-closed (the original's path without `options.standalone`
//!   credential store), and no provider runtime headers port is returned.
//! - `parseProcessAccountProviderConfigSnapshot` (an app-server host feeding account
//!   configuration) and `syncAccountProviderConfig` belong to the account path: not ported.
//! - The built-in refresh callbacks of `options.standalone` are not taken: no remote refresh is
//!   configured in this build (the original's de-Zhipu CLI has none either).
//! - `start` blocks; the registry is handed to the model factory through
//!   [`ProviderRegistryModelSource`], implemented here for `ProviderRegistryService`.

use std::sync::Arc;

use zc_contracts::model::model::ModelSelection;
use zc_provider::registry::{ModelSelectionValidation, ProviderRegistryView};
use zc_provider::registry_service::{ProviderRegistryService, ProviderRegistryServiceSnapshot};
use zc_provider::resolver::{Provider, ProviderModel};
use zc_provider::sources::Subscription;
use zc_provider_node::model_selection_config_repository::{
    NodeModelSelectionConfigRepository, NodeModelSelectionConfigRepositoryOptions,
};
use zc_provider_node::provider_config_file_codec::ProviderNodeError;
use zc_provider_node::provider_config_runtime::{
    ImportLegacyFromBuiltin, NodeProviderConfigRuntimeOptions,
};
use zc_provider_node::provider_registry_runtime::{
    NodeProviderRegistryRuntime, NodeProviderRegistryRuntimeOptions,
};
use zc_provider_node::runtime_paths::{
    ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV, resolve_node_provider_runtime_paths,
};
use zc_rt::CancelToken;

use super::legacy_cli_personal_provider_config_importer::read_legacy_cli_personal_provider_config;
use super::provider_registry_model_runtime::ProviderRegistryModelSource;

/// `ProcessProviderRegistryRuntimeOptions.standalone` (the parts this build keeps).
#[derive(Debug, Clone, Default)]
pub struct ProcessProviderRegistryStandaloneOptions {
    /// `legacyCliUserConfigFilePath`: the old CLI user file; `None` = the default path under
    /// `home`.
    pub legacy_cli_user_config_file_path: Option<String>,
    /// The home directory the default legacy path resolves against (`os.homedir()`).
    pub home: String,
}

/// `ProcessProviderRegistryRuntimeOptions`.
#[derive(Debug, Clone, Default)]
pub struct ProcessProviderRegistryRuntimeOptions {
    /// `standalone`: a CLI process that owns its configuration (imports the legacy file).
    pub standalone: Option<ProcessProviderRegistryStandaloneOptions>,
}

/// What `startProcessProviderRegistryRuntime` returns.
pub struct ProcessProviderRegistryRuntime {
    /// `runtime`.
    pub runtime: NodeProviderRegistryRuntime,
    /// `snapshot`: the registry right after start.
    pub snapshot: Arc<ProviderRegistryServiceSnapshot>,
    /// `modelSelectionConfigRepository`.
    pub model_selection_config_repository: NodeModelSelectionConfigRepository,
    /// `configuredDefaultModelSelection`.
    pub configured_default_model_selection: Option<ModelSelection>,
}

impl ProcessProviderRegistryRuntime {
    /// `dispose()`.
    pub fn dispose(&self) {
        self.model_selection_config_repository.dispose();
        self.runtime.dispose();
    }
}

impl ProviderRegistryModelSource for ProviderRegistryService {
    fn get_view(&self) -> Arc<ProviderRegistryView> {
        ProviderRegistryService::get_view(self)
    }

    fn get_provider(&self, provider_id: &str) -> Option<Provider> {
        ProviderRegistryService::get_provider(self, provider_id)
    }

    fn get_model(&self, provider_id: &str, model_id: &str) -> Option<ProviderModel> {
        ProviderRegistryService::get_model(self, provider_id, model_id)
    }

    fn validate_selection(&self, selection: &ModelSelection) -> ModelSelectionValidation {
        ProviderRegistryService::validate_selection(self, selection)
    }

    fn on_did_change(&self, listener: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        ProviderRegistryService::on_did_change(self, Arc::new(move |_event| listener()))
    }
}

/// `startProcessProviderRegistryRuntime(env, options)`: `env` answers one variable name.
pub fn start_process_provider_registry_runtime(
    env: &dyn Fn(&str) -> Option<String>,
    options: &ProcessProviderRegistryRuntimeOptions,
    cancel: &CancelToken,
) -> Result<ProcessProviderRegistryRuntime, String> {
    let paths = resolve_node_provider_runtime_paths(env)?.ok_or_else(|| {
        "缺少进程 Provider Registry 的 ZCode Built-in / Personal Config 路径".to_string()
    })?;
    let bundled_file = options.standalone.as_ref().and_then(|_| {
        env(ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    });
    let import_legacy: Option<ImportLegacyFromBuiltin> =
        options.standalone.clone().map(|standalone| {
            let import: ImportLegacyFromBuiltin = Arc::new(move |_builtin, _cancel| {
                read_legacy_cli_personal_provider_config(
                    standalone.legacy_cli_user_config_file_path.as_deref(),
                    &standalone.home,
                )
                .map_err(|error| ProviderNodeError::failed(error.to_string()))
            });
            import
        });
    let runtime = NodeProviderRegistryRuntime::new(NodeProviderRegistryRuntimeOptions {
        config: NodeProviderConfigRuntimeOptions {
            zcode_builtin_file_path: bundled_file.unwrap_or(paths.zcode_builtin_file_path),
            personal_file_path: paths.personal_file_path,
            import_legacy,
            ..NodeProviderConfigRuntimeOptions::default()
        },
        account_source: None,
        create_account_source: None,
    })
    .map_err(|error| error.to_string())?;
    if let Err(error) = runtime.start(cancel) {
        runtime.dispose();
        return Err(error.to_string());
    }
    let Some(snapshot) = runtime.registry_service.get_snapshot() else {
        runtime.dispose();
        return Err("the provider registry has no snapshot after start".to_string());
    };
    let model_selection_config_repository =
        NodeModelSelectionConfigRepository::new(NodeModelSelectionConfigRepositoryOptions {
            personal_repository: runtime.personal_repository(),
        });
    match model_selection_config_repository.read(cancel) {
        Ok(configured_default_model_selection) => Ok(ProcessProviderRegistryRuntime {
            runtime,
            snapshot,
            model_selection_config_repository,
            configured_default_model_selection,
        }),
        Err(error) => {
            model_selection_config_repository.dispose();
            runtime.dispose();
            Err(error.to_string())
        }
    }
}
