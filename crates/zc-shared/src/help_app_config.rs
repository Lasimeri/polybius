//! Port of `packages/shared/src/helpAppConfig.ts`: the help configuration (community and
//! feedback links) of the client.
//!
//! Differences from the TypeScript: the reader blocks; `fetch` is the injected
//! [`HelpAppConfigFetch`] (it gets the URL, the headers and a cancel token that fires after the
//! 10 s timeout); concurrent reads of one URL share the pending request through a slot with a
//! condition variable; the clock gives both `now` and the timeout.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_net::fetch::FetchResponse;
use zc_net::url::Url;
use zc_rt::{CancelToken, Clock};
use zc_schema::Schema;
use zc_schema::schema::{boolean, literal, object, string};

use crate::errors::SharedError;
use crate::official_platform_policy::{
    OfficialServiceKey, ZCODIUM_ISSUES_URL, is_official_service_enabled,
};
use crate::protocol::Locale;
use crate::remote_app_config::{get_community_url_from_configs, get_feedback_url_from_config};
use crate::zcode_endpoint::build_zcode_endpoint_urls;

fn help_config_schema() -> Schema {
    object([
        (
            "community_urls",
            object([
                ("zh-CN", string().optional().catch_(Value::Null)),
                ("en-US", string().optional().catch_(Value::Null)),
                ("fa-IR", string().optional().catch_(Value::Null)),
            ])
            .optional()
            .catch_(Value::Null),
        ),
        ("feedback_url", string().optional().catch_(Value::Null)),
        (
            "feedback_use_external_form",
            boolean().optional().catch_(Value::Null),
        ),
    ])
}

fn envelope_schema() -> Schema {
    object([
        ("code", literal(0)),
        (
            "data",
            object([("configs", object([("feedbackUrl", help_config_schema())]))]),
        ),
    ])
}

/// The community links by locale.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpCommunityUrls {
    /// `zh-CN`
    #[serde(rename = "zh-CN", default, skip_serializing_if = "Option::is_none")]
    pub zh_cn: Option<String>,
    /// `en-US`
    #[serde(rename = "en-US", default, skip_serializing_if = "Option::is_none")]
    pub en_us: Option<String>,
    /// `fa-IR`
    #[serde(rename = "fa-IR", default, skip_serializing_if = "Option::is_none")]
    pub fa_ir: Option<String>,
}

/// The help configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpAppConfig {
    /// The community links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community_urls: Option<HelpCommunityUrls>,
    /// The feedback link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback_url: Option<String>,
    /// Whether feedback opens an external form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback_use_external_form: Option<bool>,
}

/// The URL of the client configuration request.
pub fn build_help_app_config_url(
    endpoint: &str,
    version: &str,
    platform: Option<&str>,
) -> Result<String, SharedError> {
    let origin = build_zcode_endpoint_urls(endpoint, None)?.origin;
    let base = Url::parse(&origin).map_err(|_| SharedError::message("Invalid URL"))?;
    let mut url = base
        .join("/api/v1/client/configs")
        .map_err(|_| SharedError::message("Invalid URL"))?;
    url.append_query_pair("app_version", version);
    if let Some(platform) = platform.filter(|platform| !platform.is_empty()) {
        url.append_query_pair("platform", platform);
    }
    Ok(url.href())
}

/// Merges the remote and the local help configuration (remote first).
pub fn resolve_help_app_config(remote: &Value, local: &Value) -> HelpAppConfig {
    let schema = help_config_schema();
    let remote_config = schema.safe_parse(remote).data.unwrap_or(Value::Null);
    let local_config = schema.safe_parse(local).data.unwrap_or(Value::Null);
    let flag = |config: &Value| {
        config
            .get("feedback_use_external_form")
            .and_then(Value::as_bool)
    };
    HelpAppConfig {
        community_urls: Some(HelpCommunityUrls {
            zh_cn: get_community_url_from_configs(&remote_config, &local_config, Locale::ZhCn),
            en_us: get_community_url_from_configs(&remote_config, &local_config, Locale::EnUs),
            // fa-IR has no community site of its own yet and follows the English entry.
            fa_ir: get_community_url_from_configs(&remote_config, &local_config, Locale::EnUs),
        }),
        feedback_url: get_feedback_url_from_config(&remote_config)
            .or_else(|| get_feedback_url_from_config(&local_config)),
        // false is an explicit remote setting and must not fall back to a local true.
        feedback_use_external_form: Some(
            flag(&remote_config)
                .or_else(|| flag(&local_config))
                .unwrap_or(false),
        ),
    }
}

/// The transport of the reader: a `GET` of the URL with the headers, cancelled by the token.
pub type HelpAppConfigFetch = Arc<
    dyn Fn(&str, &[(String, String)], &CancelToken) -> Result<FetchResponse, SharedError>
        + Send
        + Sync,
>;

/// The options of [`create_help_app_config_reader`].
pub struct HelpAppConfigReaderOptions {
    /// The transport.
    pub fetch_impl: HelpAppConfigFetch,
    /// The clock (`Date.now` and the request timeout).
    pub clock: Arc<dyn Clock>,
}

type ReadOutcome = Result<HelpAppConfig, SharedError>;

#[derive(Default)]
struct PendingRead {
    outcome: Mutex<Option<ReadOutcome>>,
    ready: Condvar,
}

impl PendingRead {
    fn publish(&self, outcome: ReadOutcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome);
        self.ready.notify_all();
    }

    fn wait(&self) -> ReadOutcome {
        let mut outcome = self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(outcome) = outcome.as_ref() {
                return outcome.clone();
            }
            outcome = self
                .ready
                .wait(outcome)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

struct CacheEntry {
    expires_at: i64,
    value: Option<HelpAppConfig>,
    pending: Option<Arc<PendingRead>>,
}

/// Public help configuration is cached in memory only; gray-release responses with user
/// authentication are never shared.
pub struct HelpAppConfigReader {
    options: HelpAppConfigReaderOptions,
    entries: Mutex<HashMap<String, CacheEntry>>,
}

/// A reader with an hour-long in-memory cache per URL.
pub fn create_help_app_config_reader(options: HelpAppConfigReaderOptions) -> HelpAppConfigReader {
    HelpAppConfigReader {
        options,
        entries: Mutex::new(HashMap::new()),
    }
}

impl HelpAppConfigReader {
    fn entries(&self) -> MutexGuard<'_, HashMap<String, CacheEntry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reads the help configuration of `url`.
    pub fn read(
        &self,
        url: &str,
        headers: &[(String, String)],
        cancel: &CancelToken,
    ) -> Result<HelpAppConfig, SharedError> {
        // The audited build fetches no official help configuration; feedback goes to GitHub
        // Issues, opened by the user.
        if !is_official_service_enabled(OfficialServiceKey::ClientConfig) {
            return Ok(HelpAppConfig {
                community_urls: Some(HelpCommunityUrls {
                    zh_cn: Some(ZCODIUM_ISSUES_URL.to_owned()),
                    en_us: Some(ZCODIUM_ISSUES_URL.to_owned()),
                    fa_ir: Some(ZCODIUM_ISSUES_URL.to_owned()),
                }),
                feedback_url: Some(ZCODIUM_ISSUES_URL.to_owned()),
                feedback_use_external_form: Some(true),
            });
        }
        let pending = {
            let now = self.options.clock.wall_ms();
            let mut entries = self.entries();
            entries.retain(|_, entry| entry.pending.is_some() || entry.expires_at > now);
            if let Some(entry) = entries.get(url) {
                if let Some(pending) = &entry.pending {
                    let pending = pending.clone();
                    drop(entries);
                    return pending.wait();
                }
                if let Some(value) = entry.value.clone().filter(|_| entry.expires_at > now) {
                    return Ok(value);
                }
            }
            let pending = Arc::new(PendingRead::default());
            entries.insert(
                url.to_owned(),
                CacheEntry {
                    expires_at: 0,
                    value: None,
                    pending: Some(pending.clone()),
                },
            );
            pending
        };
        let outcome = self.fetch(url, headers, cancel);
        {
            let mut entries = self.entries();
            match &outcome {
                Ok(value) => {
                    if let Some(entry) = entries.get_mut(url) {
                        entry.value = Some(value.clone());
                        entry.expires_at = self.options.clock.wall_ms() + 60 * 60 * 1000;
                        entry.pending = None;
                    }
                }
                Err(_) => {
                    entries.remove(url);
                }
            }
        }
        pending.publish(outcome.clone());
        outcome
    }

    fn fetch(
        &self,
        url: &str,
        headers: &[(String, String)],
        cancel: &CancelToken,
    ) -> Result<HelpAppConfig, SharedError> {
        let (deadline, _timer) =
            cancel.with_deadline(self.options.clock.as_ref(), Duration::from_secs(10));
        let response = (self.options.fetch_impl)(url, headers, &deadline)?;
        if !response.ok() {
            return Err(SharedError::message(format!(
                "Help config HTTP {}",
                response.status
            )));
        }
        let body = response
            .json()
            .map_err(|error| SharedError::message(error.to_string()))?;
        let parsed = envelope_schema().parse(&body)?;
        Ok(zc_schema::typed::from_value(
            parsed["data"]["configs"]["feedbackUrl"].clone(),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn remote_settings_win_and_false_is_explicit() {
        let remote = json!({"feedback_use_external_form": false, "feedback_url": 5,
            "community_urls": {"en-US": "https://community.example.com/en"}});
        let local = json!({"feedback_use_external_form": true,
            "feedback_url": "https://feedback.example.com"});
        let config = resolve_help_app_config(&remote, &local);
        assert_eq!(config.feedback_use_external_form, Some(false));
        assert_eq!(
            config.feedback_url.as_deref(),
            Some("https://feedback.example.com")
        );
        let urls = config.community_urls.expect("urls");
        assert_eq!(urls.fa_ir, urls.en_us);
        let empty = resolve_help_app_config(&Value::Null, &json!("bad"));
        assert_eq!(empty.feedback_use_external_form, Some(false));
    }

    #[test]
    fn audited_reader_returns_the_issues_links_without_fetching() {
        let reader = create_help_app_config_reader(HelpAppConfigReaderOptions {
            fetch_impl: Arc::new(|_, _, _| Err(SharedError::message("must not fetch"))),
            clock: Arc::new(zc_rt::FakeClock::new(0)),
        });
        let config = reader
            .read(
                "https://example.test/api/v1/client/configs",
                &[],
                &CancelToken::new(),
            )
            .expect("issues links");
        assert_eq!(config.feedback_url.as_deref(), Some(ZCODIUM_ISSUES_URL));
        assert_eq!(config.feedback_use_external_form, Some(true));
    }
}
