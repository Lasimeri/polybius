//! Port of `apps/zcode-cli/packages/bootstrap/src/model-factory.ts` (41 lines): creates the
//! model adapter with its configuration.
//!
//! Difference from the TypeScript: the process-wide request security state is a `OnceLock`.

use std::sync::{Arc, OnceLock};

use zc_adapters::model::model_execution::AiSdkModelExecutionConfig;
use zc_adapters::model::request_security::ModelRequestSecurityState;
use zc_adapters::model::request_security_edition::index::create_model_request_security_state;
use zc_adapters::model::runner::{AiSdkModelAdapter, AiSdkModelAdapterOptions};
use zc_contracts::logging::logger::Logger;
use zc_contracts::model::index::ModelStatusSink;
use zc_shared::runtime_env::EnvRecord;

/// `CreateModelAdapterOptions`.
#[derive(Clone)]
pub struct CreateModelAdapterOptions {
    /// `env`.
    pub env: Option<EnvRecord>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `modelIoDir`.
    pub model_io_dir: Option<String>,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: Option<bool>,
    /// `streamIdleTimeoutMs`.
    pub stream_idle_timeout_ms: Option<f64>,
    /// `statusSink`.
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// `executionConfig`.
    pub execution_config: AiSdkModelExecutionConfig,
}

/// Reusable resources belong to the process; every execution keeps its own request state.
pub fn process_request_security_state() -> Arc<dyn ModelRequestSecurityState> {
    static STATE: OnceLock<Arc<dyn ModelRequestSecurityState>> = OnceLock::new();
    STATE
        .get_or_init(create_model_request_security_state)
        .clone()
}

/// `createModelAdapter(options)`. The original's `env: options.env` follows the spread of the
/// execution config, so an absent `env` option clears the config's env as well.
pub fn create_model_adapter(options: CreateModelAdapterOptions) -> AiSdkModelAdapter {
    let config = options.execution_config;
    AiSdkModelAdapter::new(AiSdkModelAdapterOptions {
        default_headers: config.default_headers,
        endpoint_routing_port: config.endpoint_routing_port,
        network: config.network,
        request_security_state: Some(process_request_security_state()),
        debug_dir: options.model_io_dir,
        env: options.env,
        logger: options.logger,
        model_io_full_retention_enabled: options.model_io_full_retention_enabled,
        stream_idle_timeout_ms: options.stream_idle_timeout_ms,
        status_sink: options.status_sink,
        ..Default::default()
    })
}
