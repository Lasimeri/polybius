//! Port of `apps/zcode-cli/packages/bootstrap/src/model-config.ts` (82 lines): the execution
//! configuration of the model adapter and its source headers.
//!
//! Differences from the TypeScript:
//! - DEVIATION, the identifying headers (the coordinator's ruling): this program does not present
//!   itself as the original, names no address of the original's vendor and tells a provider
//!   nothing about the machine. The chat screen's own client sends no such header, so
//!   [`build_cli_zcode_source_headers`] gives none. The original sends these to every provider
//!   (`lanes/t23/source_headers_probe.out`, 6 cases): `HTTP-Referer` (the vendor's address),
//!   `User-Agent` (`ZCode/` and the version or `unknown`), `X-ZCode-App-Version` (only with a
//!   version), `X-Title` (`Z Code@cli` or `Z Code@electron`), `X-Release-Channel`,
//!   `X-Client-Language`, `X-Client-Timezone`, `X-ZCode-Agent` (`glm`), `X-Platform`,
//!   `X-Os-Category`, `X-Os-Version`. An endpoint variable that is no URL, which makes the
//!   original throw here, is not read.
//! - The process facts the original reads itself stay inputs of
//!   [`RuntimeExecutionConfigOptions`] (`argv`, `platform`, `locale`, `time_zone`), and so do
//!   `app_version` and `source_title`; no header is made from them. `env` is required (the
//!   original defaults it to `process.env`).

use std::sync::Arc;

use zc_adapters::model::model_execution::{AiSdkModelExecutionConfig, AiSdkNetworkConfig};
use zc_contracts::interfaces::provider_endpoint_routing_port::ProviderEndpointRoutingPort;
use zc_shared::errors::SharedError;
use zc_shared::runtime_env::EnvRecord;

use crate::runtime_platform_headers::RuntimePlatformFacts;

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

/// `buildCliZCodeSourceHeaders(env, options)`: always empty in this program (see the deviation
/// in the file comment).
pub fn build_cli_zcode_source_headers(
    _env: &EnvRecord,
    _options: &RuntimeExecutionConfigOptions,
) -> Result<Vec<(String, String)>, SharedError> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The original's names from `lanes/t23/source_headers_probe.out`. The list is exact, so the
    /// deviation in the file comment is; none of these names leaves this program, whatever the
    /// inputs say.
    #[test]
    fn none_of_the_originals_identifying_headers_is_sent() {
        let mut names = BTreeSet::new();
        for line in include_str!("../../../lanes/t23/source_headers_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a recorded case");
            for header in row["headers"].as_array().expect("headers") {
                names.insert(header[0].as_str().expect("a name").to_string());
            }
        }
        assert_eq!(
            names.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "HTTP-Referer",
                "User-Agent",
                "X-Client-Language",
                "X-Client-Timezone",
                "X-Os-Category",
                "X-Os-Version",
                "X-Platform",
                "X-Release-Channel",
                "X-Title",
                "X-ZCode-Agent",
                "X-ZCode-App-Version",
            ]
        );
        for source_title in [
            None,
            Some(ModelProviderSourceTitle::Cli),
            Some(ModelProviderSourceTitle::Electron),
        ] {
            let options = RuntimeExecutionConfigOptions {
                app_version: Some("1.2.3".to_string()),
                endpoint_routing_port: None,
                network: None,
                source_title,
                argv: vec!["app-server".to_string()],
                platform: RuntimePlatformFacts::current(),
                locale: Some("en-US".to_string()),
                time_zone: Some("UTC".to_string()),
            };
            let env = EnvRecord::from([("ZCODE_APP_VERSION".to_string(), "9.9.9".to_string())]);
            let config =
                create_runtime_ai_sdk_model_execution_config(&env, &options).expect("config");
            assert_eq!(config.default_headers, Some(Vec::new()));
        }
    }
}
