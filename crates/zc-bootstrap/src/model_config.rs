//! Port of `apps/zcode-cli/packages/bootstrap/src/model-config.ts` (82 lines): the execution
//! configuration of the model adapter and its source headers.
//!
//! Differences from the TypeScript:
//! - The process facts the original reads itself are inputs of
//!   [`RuntimeExecutionConfigOptions`]: `process.argv` (`argv`, used when `sourceTitle` is
//!   absent), the platform facts (`platform`) and `Intl.DateTimeFormat().resolvedOptions()`
//!   (`locale`, `time_zone`; absent prints `unknown`, as the original does for a value that is
//!   not printable). `env` is required (the original defaults it to `process.env`).
//! - `resolveRuntimeZCodeEndpointOrigin` can throw; the error is returned.
//! - The header record is a `Vec` of name and value pairs in the original's key order.

use std::sync::Arc;

use zc_adapters::model::model_execution::{AiSdkModelExecutionConfig, AiSdkNetworkConfig};
use zc_contracts::interfaces::provider_endpoint_routing_port::ProviderEndpointRoutingPort;
use zc_shared::env::ZCODE_APP_VERSION_ENV;
use zc_shared::errors::SharedError;
use zc_shared::runtime_env::EnvRecord;
use zc_shared::zcode_endpoint::{resolve_runtime_zcode_endpoint_origin, resolve_runtime_zcode_env};

use crate::runtime_platform_headers::{
    RuntimePlatformFacts, create_runtime_platform_headers, normalize_printable_header_value,
};

/// `ModelProviderSourceTitle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelProviderSourceTitle {
    /// `"cli"`.
    Cli,
    /// `"electron"`.
    Electron,
}

impl ModelProviderSourceTitle {
    /// The literal.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelProviderSourceTitle::Cli => "cli",
            ModelProviderSourceTitle::Electron => "electron",
        }
    }
}

/// `RuntimeExecutionConfigOptions`, with the process facts the original reads itself.
#[derive(Clone)]
pub struct RuntimeExecutionConfigOptions {
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `endpointRoutingPort`.
    pub endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// `network`.
    pub network: Option<AiSdkNetworkConfig>,
    /// `sourceTitle`.
    pub source_title: Option<ModelProviderSourceTitle>,
    /// `process.argv`.
    pub argv: Vec<String>,
    /// `process.platform`, `os.arch()`, `os.release()`.
    pub platform: RuntimePlatformFacts,
    /// `Intl.DateTimeFormat().resolvedOptions().locale`.
    pub locale: Option<String>,
    /// `Intl.DateTimeFormat().resolvedOptions().timeZone`.
    pub time_zone: Option<String>,
}

/// `createRuntimeAiSdkModelExecutionConfig(env, options)`.
pub fn create_runtime_ai_sdk_model_execution_config(
    env: &EnvRecord,
    options: &RuntimeExecutionConfigOptions,
) -> Result<AiSdkModelExecutionConfig, SharedError> {
    let network = normalize_ai_sdk_network_config(options.network.as_ref());
    Ok(AiSdkModelExecutionConfig {
        default_headers: Some(build_cli_zcode_source_headers(env, options)?),
        endpoint_routing_port: options.endpoint_routing_port.clone(),
        env: Some(env.clone()),
        network,
    })
}

fn normalize_ai_sdk_network_config(
    network: Option<&AiSdkNetworkConfig>,
) -> Option<AiSdkNetworkConfig> {
    let network = network?;
    let present = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());
    let normalized = AiSdkNetworkConfig {
        ca_cert_file: present(&network.ca_cert_file),
        http_proxy: present(&network.http_proxy),
        no_proxy: present(&network.no_proxy),
    };
    if normalized.ca_cert_file.is_none()
        && normalized.http_proxy.is_none()
        && normalized.no_proxy.is_none()
    {
        return None;
    }
    Some(normalized)
}

/// `buildCliZCodeSourceHeaders(env, options)`.
pub fn build_cli_zcode_source_headers(
    env: &EnvRecord,
    options: &RuntimeExecutionConfigOptions,
) -> Result<Vec<(String, String)>, SharedError> {
    let source_title = options
        .source_title
        .unwrap_or_else(|| detect_default_provider_source_title(&options.argv));
    let app_version = resolve_app_version_for_headers(env, options);
    let locale = normalize_printable_header_value(options.locale.as_deref());
    let timezone = normalize_printable_header_value(options.time_zone.as_deref());
    let mut headers = vec![
        (
            "HTTP-Referer".to_string(),
            resolve_runtime_zcode_endpoint_origin(env, None)?,
        ),
        (
            "User-Agent".to_string(),
            format!("ZCode/{}", app_version.as_deref().unwrap_or("unknown")),
        ),
    ];
    if let Some(app_version) = &app_version {
        headers.push(("X-ZCode-App-Version".to_string(), app_version.clone()));
    }
    headers.push((
        "X-Title".to_string(),
        format!("Z Code@{}", source_title.as_str()),
    ));
    headers.push((
        "X-Release-Channel".to_string(),
        resolve_runtime_zcode_env(env).as_str().to_string(),
    ));
    headers.push((
        "X-Client-Language".to_string(),
        locale.unwrap_or_else(|| "unknown".to_string()),
    ));
    headers.push((
        "X-Client-Timezone".to_string(),
        timezone.unwrap_or_else(|| "unknown".to_string()),
    ));
    headers.push(("X-ZCode-Agent".to_string(), "glm".to_string()));
    for (name, value) in create_runtime_platform_headers(&options.platform) {
        match headers.iter_mut().find(|(existing, _)| *existing == name) {
            Some(entry) => entry.1 = value,
            None => headers.push((name, value)),
        }
    }
    Ok(headers)
}

fn resolve_app_version_for_headers(
    env: &EnvRecord,
    options: &RuntimeExecutionConfigOptions,
) -> Option<String> {
    let value = env
        .get(ZCODE_APP_VERSION_ENV)
        .map(String::as_str)
        .or(options.app_version.as_deref());
    normalize_printable_header_value(value)
}

fn detect_default_provider_source_title(argv: &[String]) -> ModelProviderSourceTitle {
    if argv
        .iter()
        .any(|arg| arg == "app-server" || arg == "agent-server")
    {
        ModelProviderSourceTitle::Electron
    } else {
        ModelProviderSourceTitle::Cli
    }
}
