//! Port of `apps/zcode-cli/packages/adapters/src/model/errors.ts` (68 lines): the errors of the
//! AI SDK model adapter.

use std::fmt;

use serde_json::{Map, Value, json};
use zc_contracts::model::index::{ModelErrorCode, ModelFailureReason, ModelUsage};

/// The attribution source of an adapter error (`ModelErrorSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelErrorSource {
    /// `"network"`.
    Network,
    /// `"provider"`.
    Provider,
    /// `"runtime"`.
    Runtime,
}

impl ModelErrorSource {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelErrorSource::Network => "network",
            ModelErrorSource::Provider => "provider",
            ModelErrorSource::Runtime => "runtime",
        }
    }
}

/// The identity fields of [`create_local_provider_configuration_error_context`]
/// (`Pick<LocalProviderConfigurationErrorContext, "envKey" | "modelId" | "providerId">`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalProviderConfigurationErrorIdentity {
    /// `envKey`.
    pub env_key: Option<String>,
    /// `modelId`.
    pub model_id: Option<String>,
    /// `providerId`.
    pub provider_id: String,
}

/// The context of a local provider configuration error
/// (`createLocalProviderConfigurationErrorContext`), as the JSON record the TypeScript builds.
pub fn create_local_provider_configuration_error_context(
    context: &LocalProviderConfigurationErrorIdentity,
) -> Map<String, Value> {
    // A missing provider and a wrong auth configuration happen before the request exists and
    // never pass through the runner's normalization; the model execution boundary keeps the
    // runtime attribution so monitoring does not blame the upstream provider.
    let mut record = Map::new();
    if let Some(env_key) = &context.env_key {
        record.insert("envKey".into(), json!(env_key));
    }
    if let Some(model_id) = &context.model_id {
        record.insert("modelId".into(), json!(model_id));
    }
    record.insert("providerId".into(), json!(context.provider_id));
    record.insert(
        "reason".into(),
        json!(ModelFailureReason::ProviderNotConfigured.as_str()),
    );
    record.insert("retryable".into(), json!(false));
    record.insert("source".into(), json!(ModelErrorSource::Runtime.as_str()));
    record
}

/// The options of [`AiSdkModelAdapterError::new`] (`AiSdkModelAdapterErrorOptions`).
#[derive(Debug, Clone, Default)]
pub struct AiSdkModelAdapterErrorOptions {
    /// `cause`: the underlying error, kept as its JSON description.
    pub cause: Option<Value>,
    /// `context`.
    pub context: Option<Map<String, Value>>,
    /// `usage`.
    pub usage: Option<ModelUsage>,
}

/// An adapter error (`AiSdkModelAdapterError`).
#[derive(Debug, Clone)]
pub struct AiSdkModelAdapterError {
    /// The error code.
    pub code: ModelErrorCode,
    /// The message.
    pub message: String,
    /// The cause.
    pub cause: Option<Value>,
    /// Extra context.
    pub context: Option<Map<String, Value>>,
    /// Usage observed before the failure.
    pub usage: Option<ModelUsage>,
}

impl AiSdkModelAdapterError {
    /// The class name of the TS error.
    pub const NAME: &'static str = "AiSdkModelAdapterError";

    /// A new error.
    pub fn new(
        code: ModelErrorCode,
        message: impl Into<String>,
        options: Option<AiSdkModelAdapterErrorOptions>,
    ) -> Self {
        let options = options.unwrap_or_default();
        AiSdkModelAdapterError {
            code,
            message: message.into(),
            cause: options.cause,
            context: options.context,
            usage: options.usage,
        }
    }

    /// Replaces the context (`enrichContext`).
    pub fn enrich_context(mut self, context: Map<String, Value>) -> Self {
        self.context = Some(context);
        self
    }
}

impl fmt::Display for AiSdkModelAdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AiSdkModelAdapterError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_configuration_context_keeps_key_order() {
        let context = create_local_provider_configuration_error_context(
            &LocalProviderConfigurationErrorIdentity {
                env_key: Some("K".into()),
                model_id: None,
                provider_id: "p".into(),
            },
        );
        assert_eq!(
            Value::Object(context).to_string(),
            r#"{"envKey":"K","providerId":"p","reason":"provider_not_configured","retryable":false,"source":"runtime"}"#
        );
    }
}
