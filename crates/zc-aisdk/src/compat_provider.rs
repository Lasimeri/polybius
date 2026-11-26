//! `createOpenAICompatible` of `@ai-sdk/openai-compatible` 2.0.60 (`src/openai-compatible-provider.ts`)
//! and the default error structure (`src/openai-compatible-error.ts`).
//!
//! Only the chat model is ported: ZCodium calls the provider as a function (`provider(modelId)`,
//! the chat model). The completion, embedding and image models, `queryParams`,
//! `transformRequestBody`, `metadataExtractor`, `convertUsage` and `supportedUrls` settings are
//! not ported because no caller passes them (lanes/m1/API.md lists them).

use std::sync::Arc;

use serde_json::Value;
use zc_net::client::{Client, ClientOptions};
use zc_schema::schema::{Schema, any, number, object, string, union};

use crate::compat_chat::{CompatChatConfig, OpenAICompatibleChatLanguageModel};
use crate::fetch::{NetFetch, SharedFetch};
use crate::http::{DEFAULT_RUNTIME_USER_AGENT, ErrorStructure, with_user_agent_suffix};
use crate::types::HeaderList;
use crate::util::without_trailing_slash;

/// The version of `@ai-sdk/openai-compatible` whose behaviour (and user agent) is ported.
pub const OPENAI_COMPATIBLE_VERSION: &str = "2.0.60";

/// `openaiCompatibleErrorDataSchema`.
pub fn openai_compatible_error_data_schema() -> Schema {
    object([(
        "error",
        object([
            ("message", string()),
            ("type", string().nullish()),
            ("param", any().nullish()),
            ("code", union(vec![string(), number()]).nullish()),
        ]),
    )])
}

fn error_message(data: &Value) -> String {
    data.get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `defaultOpenAICompatibleErrorStructure`.
pub fn default_openai_compatible_error_structure() -> ErrorStructure {
    ErrorStructure {
        error_schema: openai_compatible_error_data_schema(),
        error_to_message: error_message,
    }
}

/// `OpenAICompatibleProviderSettings` (the settings ZCodium passes).
#[derive(Clone, Default)]
pub struct OpenAICompatibleProviderSettings {
    /// The base URL (`https://host/v1`); a trailing slash is removed.
    pub base_url: String,
    /// The provider name: `<name>.chat` is the provider id, `<name>` the provider options key.
    pub name: String,
    /// Sent as `Authorization: Bearer <key>` when non-empty.
    pub api_key: Option<String>,
    /// Extra headers of every request.
    pub headers: Option<HeaderList>,
    /// The `fetch` to send through (default: [`NetFetch`] over a default `zc_net` client).
    pub fetch: Option<SharedFetch>,
    /// Request usage in streams (`stream_options.include_usage`).
    pub include_usage: Option<bool>,
    /// Send JSON schemas as `response_format: json_schema` (else `json_object`).
    pub supports_structured_outputs: Option<bool>,
    /// The runtime part of the user agent (default [`DEFAULT_RUNTIME_USER_AGENT`]).
    pub runtime_user_agent: Option<String>,
}

/// The provider returned by [`create_openai_compatible`].
#[derive(Clone)]
pub struct OpenAICompatibleProvider {
    settings: OpenAICompatibleProviderSettings,
    base_url: String,
    fetch: SharedFetch,
}

/// `createOpenAICompatible(settings)`.
pub fn create_openai_compatible(
    settings: OpenAICompatibleProviderSettings,
) -> OpenAICompatibleProvider {
    let fetch = settings
        .fetch
        .clone()
        .unwrap_or_else(|| Arc::new(NetFetch::new(Client::new(ClientOptions::default()))));
    OpenAICompatibleProvider {
        base_url: without_trailing_slash(&settings.base_url).to_string(),
        settings,
        fetch,
    }
}

impl OpenAICompatibleProvider {
    /// `getHeaders()`: `Authorization` (when an API key is set), the settings' headers, and the
    /// user agent suffix `ai-sdk/openai-compatible/2.0.60`, as `withUserAgentSuffix` returns them.
    pub fn headers(&self) -> HeaderList {
        let mut headers: HeaderList = Vec::new();
        if let Some(key) = self.settings.api_key.as_ref().filter(|k| !k.is_empty()) {
            headers.push(("Authorization".into(), Some(format!("Bearer {key}"))));
        }
        if let Some(extra) = &self.settings.headers {
            headers = crate::http::combine_headers(&[Some(&headers), Some(extra)]);
        }
        let suffix = format!("ai-sdk/openai-compatible/{OPENAI_COMPATIBLE_VERSION}");
        with_user_agent_suffix(&headers, &[&suffix])
            .into_iter()
            .map(|(k, v)| (k, Some(v)))
            .collect()
    }

    /// `provider(modelId)` / `provider.chatModel(modelId)`.
    pub fn chat_model(&self, model_id: &str) -> OpenAICompatibleChatLanguageModel {
        OpenAICompatibleChatLanguageModel::new(
            model_id,
            CompatChatConfig {
                provider: format!("{}.chat", self.settings.name),
                base_url: self.base_url.clone(),
                headers: self.headers(),
                fetch: self.fetch.clone(),
                include_usage: self.settings.include_usage.unwrap_or(false),
                supports_structured_outputs: self
                    .settings
                    .supports_structured_outputs
                    .unwrap_or(false),
                error_structure: default_openai_compatible_error_structure(),
                runtime_user_agent: self
                    .settings
                    .runtime_user_agent
                    .clone()
                    .unwrap_or_else(|| DEFAULT_RUNTIME_USER_AGENT.to_string()),
            },
        )
    }

    /// `provider.languageModel(modelId)` (the chat model).
    pub fn language_model(&self, model_id: &str) -> OpenAICompatibleChatLanguageModel {
        self.chat_model(model_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LanguageModel;

    #[test]
    fn headers_and_provider_id() {
        let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
            base_url: "http://h/v1/".into(),
            name: "mock".into(),
            api_key: Some("k".into()),
            headers: Some(vec![("X-A".into(), Some("1".into()))]),
            ..Default::default()
        });
        assert_eq!(
            provider.headers(),
            vec![
                ("authorization".to_string(), Some("Bearer k".to_string())),
                (
                    "user-agent".to_string(),
                    Some("ai-sdk/openai-compatible/2.0.60".to_string())
                ),
                ("x-a".to_string(), Some("1".to_string())),
            ]
        );
        let model = provider.chat_model("m");
        assert_eq!(model.provider(), "mock.chat");
        assert_eq!(model.model_id(), "m");
    }

    #[test]
    fn empty_api_key_sends_no_authorization() {
        let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
            base_url: "http://h".into(),
            name: "p".into(),
            api_key: Some(String::new()),
            ..Default::default()
        });
        assert!(provider.headers().iter().all(|(k, _)| k != "authorization"));
    }
}
