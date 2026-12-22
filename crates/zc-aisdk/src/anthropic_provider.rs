//! `createAnthropic` of `@ai-sdk/anthropic` 3.0.81 (`src/anthropic-provider.ts`) and the
//! `loadApiKey` / `loadOptionalSetting` helpers of `@ai-sdk/provider-utils` 4.0.27 it calls.
//!
//! The provider is a value with `language_model` / `chat` / `messages` (the TypeScript provider
//! is also callable as a function; ZCodium calls `languageModel`). The environment variables
//! `ANTHROPIC_BASE_URL` and `ANTHROPIC_API_KEY` are read by [`create_anthropic`] only; the
//! function under test, [`create_anthropic_with_env`], takes them as a lookup. The headers are
//! built per call, as `getHeaders()` is, so a missing API key fails the call
//! (`AI_LoadAPIKeyError`), not the factory. Embedding and image models (which throw
//! `NoSuchModelError`) and `provider.tools` (the tool factories are `ToolKind::Provider` values
//! built by the adapters) are not ported.

use std::sync::Arc;

use zc_net::client::{Client, ClientOptions};

use crate::anthropic_messages::{AnthropicMessagesConfig, AnthropicMessagesLanguageModel};
use crate::error::{AiError, NamedError};
use crate::fetch::{NetFetch, SharedFetch};
use crate::http::{DEFAULT_RUNTIME_USER_AGENT, combine_headers, with_user_agent_suffix};
use crate::types::{HeaderList, SupportedUrls};
use crate::util::{IdGenerator, without_trailing_slash};

/// The version of `@ai-sdk/anthropic` whose behaviour (and user agent) is ported.
pub const ANTHROPIC_VERSION: &str = "3.0.81";

/// The default base URL.
pub const ANTHROPIC_DEFAULT_BASE_URL: &str = "https://api.anthropic.com/v1";

/// `AnthropicProviderSettings`.
#[derive(Clone, Default)]
pub struct AnthropicProviderSettings {
    /// The base URL (default `ANTHROPIC_BASE_URL`, then `https://api.anthropic.com/v1`).
    pub base_url: Option<String>,
    /// Sent as `x-api-key` (default `ANTHROPIC_API_KEY`).
    pub api_key: Option<String>,
    /// Sent as `Authorization: Bearer <token>` in place of `x-api-key`.
    pub auth_token: Option<String>,
    /// Extra headers of every request.
    pub headers: Option<HeaderList>,
    /// The `fetch` to send through (default: [`NetFetch`] over a default `zc_net` client).
    pub fetch: Option<SharedFetch>,
    /// The provider id (default `anthropic.messages`).
    pub name: Option<String>,
    /// The id generator of source parts (default `generateId`).
    pub generate_id: Option<IdGenerator>,
    /// The runtime part of the user agent (default [`DEFAULT_RUNTIME_USER_AGENT`]).
    pub runtime_user_agent: Option<String>,
}

/// The provider returned by [`create_anthropic`].
#[derive(Clone)]
pub struct AnthropicProvider {
    settings: AnthropicProviderSettings,
    base_url: String,
    provider_name: String,
    env_api_key: Option<String>,
    fetch: SharedFetch,
}

/// `createAnthropic(options)`, reading `ANTHROPIC_BASE_URL` and `ANTHROPIC_API_KEY` from the
/// process environment.
pub fn create_anthropic(settings: AnthropicProviderSettings) -> Result<AnthropicProvider, AiError> {
    create_anthropic_with_env(settings, |name| std::env::var(name).ok())
}

/// `createAnthropic(options)` with `env` as `process.env`.
pub fn create_anthropic_with_env(
    settings: AnthropicProviderSettings,
    env: impl Fn(&str) -> Option<String>,
) -> Result<AnthropicProvider, AiError> {
    let base_url = settings
        .base_url
        .clone()
        .or_else(|| env("ANTHROPIC_BASE_URL"))
        .map(|url| without_trailing_slash(&url).to_string())
        .unwrap_or_else(|| ANTHROPIC_DEFAULT_BASE_URL.to_string());
    let provider_name = settings
        .name
        .clone()
        .unwrap_or_else(|| "anthropic.messages".to_string());
    let has_key = settings.api_key.as_ref().is_some_and(|k| !k.is_empty());
    let has_token = settings.auth_token.as_ref().is_some_and(|t| !t.is_empty());
    if has_key && has_token {
        return Err(AiError::InvalidArgument {
            argument: "apiKey/authToken".into(),
            message:
                "Both apiKey and authToken were provided. Please use only one authentication method."
                    .into(),
            value: None,
            cause: None,
        });
    }
    let fetch = settings
        .fetch
        .clone()
        .unwrap_or_else(|| Arc::new(NetFetch::new(Client::new(ClientOptions::default()))));
    Ok(AnthropicProvider {
        env_api_key: env("ANTHROPIC_API_KEY"),
        base_url,
        provider_name,
        settings,
        fetch,
    })
}

impl AnthropicProvider {
    /// `getHeaders()`: `anthropic-version`, the authentication header, the settings' headers,
    /// and the user agent suffix `ai-sdk/anthropic/3.0.81`, as `withUserAgentSuffix` returns
    /// them. Fails with `AI_LoadAPIKeyError` when neither a token nor a key is available.
    pub fn headers(&self) -> Result<HeaderList, AiError> {
        let mut headers: HeaderList = vec![("anthropic-version".into(), Some("2023-06-01".into()))];
        match self.settings.auth_token.as_ref().filter(|t| !t.is_empty()) {
            Some(token) => headers.push(("Authorization".into(), Some(format!("Bearer {token}")))),
            None => {
                let key = match (&self.settings.api_key, &self.env_api_key) {
                    (Some(key), _) => key.clone(),
                    (None, Some(key)) => key.clone(),
                    (None, None) => {
                        return Err(AiError::custom(NamedError::new(
                            "AI_LoadAPIKeyError",
                            "Anthropic API key is missing. Pass it using the 'apiKey' parameter or the ANTHROPIC_API_KEY environment variable.",
                        )));
                    }
                };
                headers.push(("x-api-key".into(), Some(key)));
            }
        }
        if let Some(extra) = &self.settings.headers {
            headers = combine_headers(&[Some(&headers), Some(extra)]);
        }
        let suffix = format!("ai-sdk/anthropic/{ANTHROPIC_VERSION}");
        Ok(with_user_agent_suffix(&headers, &[&suffix])
            .into_iter()
            .map(|(k, v)| (k, Some(v)))
            .collect())
    }

    /// `provider.languageModel(modelId)` (also `provider(modelId)`, `.chat`, `.messages`).
    pub fn language_model(&self, model_id: &str) -> AnthropicMessagesLanguageModel {
        let provider = self.clone();
        AnthropicMessagesLanguageModel::new(
            model_id,
            AnthropicMessagesConfig {
                provider: self.provider_name.clone(),
                base_url: self.base_url.clone(),
                headers: Arc::new(move || provider.headers()),
                fetch: self.fetch.clone(),
                generate_id: self.settings.generate_id.clone(),
                supported_urls: anthropic_supported_urls(),
                runtime_user_agent: self
                    .settings
                    .runtime_user_agent
                    .clone()
                    .unwrap_or_else(|| DEFAULT_RUNTIME_USER_AGENT.to_string()),
            },
        )
    }

    /// `provider.chat(modelId)`.
    pub fn chat(&self, model_id: &str) -> AnthropicMessagesLanguageModel {
        self.language_model(model_id)
    }

    /// `provider.messages(modelId)`.
    pub fn messages(&self, model_id: &str) -> AnthropicMessagesLanguageModel {
        self.language_model(model_id)
    }
}

/// The `supportedUrls` of the provider's models: HTTP(S) URLs of images and PDFs.
fn anthropic_supported_urls() -> SupportedUrls {
    vec![
        ("image/*".into(), vec![r"^https?:\/\/.*$".into()]),
        ("application/pdf".into(), vec![r"^https?:\/\/.*$".into()]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LanguageModel;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn headers_and_provider_id() {
        let provider = create_anthropic_with_env(
            AnthropicProviderSettings {
                base_url: Some("http://h/v1/".into()),
                api_key: Some("k".into()),
                headers: Some(vec![("X-A".into(), Some("1".into()))]),
                ..Default::default()
            },
            no_env,
        )
        .expect("valid settings");
        assert_eq!(
            provider.headers().expect("key present"),
            vec![
                (
                    "anthropic-version".to_string(),
                    Some("2023-06-01".to_string())
                ),
                (
                    "user-agent".to_string(),
                    Some("ai-sdk/anthropic/3.0.81".to_string())
                ),
                ("x-a".to_string(), Some("1".to_string())),
                ("x-api-key".to_string(), Some("k".to_string())),
            ]
        );
        let model = provider.language_model("m");
        assert_eq!(model.provider(), "anthropic.messages");
        assert_eq!(model.model_id(), "m");
    }

    #[test]
    fn key_and_token_conflict_and_missing_key() {
        let both = create_anthropic_with_env(
            AnthropicProviderSettings {
                api_key: Some("k".into()),
                auth_token: Some("t".into()),
                ..Default::default()
            },
            no_env,
        );
        assert_eq!(
            both.err().map(|e| e.message()).as_deref(),
            Some(
                "Both apiKey and authToken were provided. Please use only one authentication method."
            )
        );
        let missing = create_anthropic_with_env(AnthropicProviderSettings::default(), no_env)
            .expect("the factory itself does not need a key");
        let error = missing.headers().expect_err("no key");
        assert_eq!(error.name(), "AI_LoadAPIKeyError");
        let from_env = create_anthropic_with_env(AnthropicProviderSettings::default(), |name| {
            (name == "ANTHROPIC_API_KEY").then(|| "env-key".to_string())
        })
        .expect("valid");
        assert!(
            from_env
                .headers()
                .expect("env key")
                .contains(&("x-api-key".to_string(), Some("env-key".to_string())))
        );
    }
}
