//! `createOpenAI` of `@ai-sdk/openai` 3.0.65 (`src/openai-provider.ts`), the responses model only.
//!
//! ZCodium creates `createOpenAI(...).responses(modelId)` and nothing else from this package, so
//! the chat, completion, embedding, image, transcription and speech models and `provider.tools`
//! are not ported (lanes/m1/API.md section 4). The environment variables `OPENAI_BASE_URL` and
//! `OPENAI_API_KEY` are read by [`create_openai`] only; [`create_openai_with_env`] takes them as a
//! lookup. The headers are built per call, as `getHeaders()` is, so a missing API key fails the
//! call (`AI_LoadAPIKeyError`), not the factory.

use std::sync::Arc;

use zc_net::client::{Client, ClientOptions};

use crate::error::{AiError, NamedError};
use crate::fetch::{NetFetch, SharedFetch};
use crate::http::{DEFAULT_RUNTIME_USER_AGENT, combine_headers, with_user_agent_suffix};
use crate::openai_responses::{OpenAIResponsesConfig, OpenAIResponsesLanguageModel};
use crate::types::HeaderList;
use crate::util::without_trailing_slash;

/// The version of `@ai-sdk/openai` whose behaviour (and user agent) is ported.
pub const OPENAI_VERSION: &str = "3.0.65";

/// The default base URL.
pub const OPENAI_DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

/// `OpenAIProviderSettings`.
#[derive(Clone, Default)]
pub struct OpenAIProviderSettings {
    /// The base URL (default `OPENAI_BASE_URL`, then `https://api.openai.com/v1`).
    pub base_url: Option<String>,
    /// Sent as `Authorization: Bearer <key>` (default `OPENAI_API_KEY`).
    pub api_key: Option<String>,
    /// `OpenAI-Organization`.
    pub organization: Option<String>,
    /// `OpenAI-Project`.
    pub project: Option<String>,
    /// Extra headers of every request.
    pub headers: Option<HeaderList>,
    /// The `fetch` to send through (default: [`NetFetch`] over a default `zc_net` client).
    pub fetch: Option<SharedFetch>,
    /// The provider name (default `openai`); the responses model is `<name>.responses`.
    pub name: Option<String>,
    /// The runtime part of the user agent (default [`DEFAULT_RUNTIME_USER_AGENT`]).
    pub runtime_user_agent: Option<String>,
}

/// The provider returned by [`create_openai`].
#[derive(Clone)]
pub struct OpenAIProvider {
    settings: OpenAIProviderSettings,
    base_url: String,
    provider_name: String,
    env_api_key: Option<String>,
    fetch: SharedFetch,
}

/// `createOpenAI(options)`, reading `OPENAI_BASE_URL` and `OPENAI_API_KEY` from the process
/// environment.
pub fn create_openai(settings: OpenAIProviderSettings) -> OpenAIProvider {
    create_openai_with_env(settings, |name| std::env::var(name).ok())
}

/// `createOpenAI(options)` with `env` as `process.env`.
pub fn create_openai_with_env(
    settings: OpenAIProviderSettings,
    env: impl Fn(&str) -> Option<String>,
) -> OpenAIProvider {
    let base_url = settings
        .base_url
        .clone()
        .or_else(|| env("OPENAI_BASE_URL"))
        .map(|url| without_trailing_slash(&url).to_string())
        .unwrap_or_else(|| OPENAI_DEFAULT_BASE_URL.to_string());
    let provider_name = settings
        .name
        .clone()
        .unwrap_or_else(|| "openai".to_string());
    let fetch = settings
        .fetch
        .clone()
        .unwrap_or_else(|| Arc::new(NetFetch::new(Client::new(ClientOptions::default()))));
    OpenAIProvider {
        env_api_key: env("OPENAI_API_KEY"),
        base_url,
        provider_name,
        settings,
        fetch,
    }
}

impl OpenAIProvider {
    /// `getHeaders()`: `Authorization`, `OpenAI-Organization`, `OpenAI-Project`, the settings'
    /// headers and the user agent suffix `ai-sdk/openai/3.0.65`, as `withUserAgentSuffix` returns
    /// them. Fails with `AI_LoadAPIKeyError` when no key is available.
    pub fn headers(&self) -> Result<HeaderList, AiError> {
        let key = match (&self.settings.api_key, &self.env_api_key) {
            (Some(key), _) | (None, Some(key)) => key.clone(),
            (None, None) => {
                return Err(AiError::custom(NamedError::new(
                    "AI_LoadAPIKeyError",
                    "OpenAI API key is missing. Pass it using the 'apiKey' parameter or the OPENAI_API_KEY environment variable.",
                )));
            }
        };
        let mut headers: HeaderList = vec![
            ("Authorization".into(), Some(format!("Bearer {key}"))),
            (
                "OpenAI-Organization".into(),
                self.settings.organization.clone(),
            ),
            ("OpenAI-Project".into(), self.settings.project.clone()),
        ];
        if let Some(extra) = &self.settings.headers {
            headers = combine_headers(&[Some(&headers), Some(extra)]);
        }
        let suffix = format!("ai-sdk/openai/{OPENAI_VERSION}");
        Ok(with_user_agent_suffix(&headers, &[&suffix])
            .into_iter()
            .map(|(k, v)| (k, Some(v)))
            .collect())
    }

    /// `provider.responses(modelId)` (also `provider(modelId)` and `.languageModel`).
    pub fn responses(&self, model_id: &str) -> OpenAIResponsesLanguageModel {
        let provider = self.clone();
        OpenAIResponsesLanguageModel::new(
            model_id,
            OpenAIResponsesConfig {
                provider: format!("{}.responses", self.provider_name),
                base_url: self.base_url.clone(),
                headers: Arc::new(move || provider.headers()),
                fetch: self.fetch.clone(),
                file_id_prefixes: Some(vec!["file-".to_string()]),
                runtime_user_agent: self
                    .settings
                    .runtime_user_agent
                    .clone()
                    .unwrap_or_else(|| DEFAULT_RUNTIME_USER_AGENT.to_string()),
            },
        )
    }

    /// `provider.languageModel(modelId)`: the responses model.
    pub fn language_model(&self, model_id: &str) -> OpenAIResponsesLanguageModel {
        self.responses(model_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LanguageModel;

    #[test]
    fn headers_provider_id_and_missing_key() {
        let provider = create_openai_with_env(
            OpenAIProviderSettings {
                base_url: Some("http://h/v1/".into()),
                api_key: Some("k".into()),
                project: Some("p".into()),
                headers: Some(vec![("X-A".into(), Some("1".into()))]),
                ..Default::default()
            },
            |_| None,
        );
        assert_eq!(
            provider.headers().expect("key present"),
            vec![
                ("authorization".to_string(), Some("Bearer k".to_string())),
                ("openai-project".to_string(), Some("p".to_string())),
                (
                    "user-agent".to_string(),
                    Some("ai-sdk/openai/3.0.65".to_string())
                ),
                ("x-a".to_string(), Some("1".to_string())),
            ]
        );
        let model = provider.responses("gpt-x");
        assert_eq!(model.provider(), "openai.responses");
        let missing = create_openai_with_env(OpenAIProviderSettings::default(), |_| None);
        assert_eq!(
            missing.headers().expect_err("no key").name(),
            "AI_LoadAPIKeyError"
        );
    }
}
