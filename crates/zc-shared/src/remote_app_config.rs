//! Port of `packages/shared/src/remoteAppConfig.ts`: readers of the remote app configuration
//! (feedback, community channels, forced update), each tolerant of any JSON input.
//!
//! Differences from the TypeScript: the config is a `serde_json::Value`; `LocaleUrlMap`
//! (`Partial<Record<Locale, string>>`) is a struct with one optional URL per locale; `trim()`
//! uses the JavaScript whitespace set.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;

use crate::protocol::Locale;

/// One optional URL per locale (`Partial<Record<Locale, string>>`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LocaleUrlMap {
    /// Simplified Chinese.
    #[serde(rename = "zh-CN", default, skip_serializing_if = "Option::is_none")]
    pub zh_cn: Option<String>,
    /// English.
    #[serde(rename = "en-US", default, skip_serializing_if = "Option::is_none")]
    pub en_us: Option<String>,
    /// Persian.
    #[serde(rename = "fa-IR", default, skip_serializing_if = "Option::is_none")]
    pub fa_ir: Option<String>,
}

impl LocaleUrlMap {
    /// The URL of one locale (`map[locale]`).
    pub fn get(&self, locale: Locale) -> Option<&str> {
        match locale {
            Locale::ZhCn => self.zh_cn.as_deref(),
            Locale::EnUs => self.en_us.as_deref(),
            Locale::FaIr => self.fa_ir.as_deref(),
        }
    }
}

/// `typeof value === "object" && value != null` (arrays included).
fn is_record(value: &Value) -> bool {
    matches!(value, Value::Object(_) | Value::Array(_))
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn sanitize_url(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !js_trim(text).is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// The feedback URL of a config.
pub fn get_feedback_url_from_config(config: &Value) -> Option<String> {
    if !is_record(config) {
        return None;
    }
    sanitize_url(config.get("feedback_url"))
}

/// The feedback API base of a config.
pub fn get_feedback_api_base_from_config(config: &Value) -> Option<String> {
    if !is_record(config) {
        return None;
    }
    sanitize_url(config.get("feedback_api_base"))
}

/// Whether feedback uses the external form (`true` or `"true"`).
pub fn get_feedback_use_external_form_from_config(config: &Value) -> bool {
    if !is_record(config) {
        return false;
    }
    matches!(
        config.get("feedback_use_external_form"),
        Some(Value::Bool(true))
    ) || config
        .get("feedback_use_external_form")
        .and_then(Value::as_str)
        == Some("true")
}

/// The community URLs of a config (zh-CN and en-US only).
pub fn get_community_urls_from_config(config: &Value) -> LocaleUrlMap {
    if !is_record(config) {
        return LocaleUrlMap::default();
    }
    let Some(raw) = config
        .get("community_urls")
        .filter(|value| is_record(value))
    else {
        return LocaleUrlMap::default();
    };
    LocaleUrlMap {
        zh_cn: sanitize_url(raw.get("zh-CN")),
        en_us: sanitize_url(raw.get("en-US")),
        fa_ir: None,
    }
}

/// The community URL of one locale.
pub fn get_community_url_from_config(config: &Value, locale: Locale) -> Option<String> {
    get_community_urls_from_config(config)
        .get(locale)
        .map(str::to_string)
}

/// The community URL of one locale from the remote config, else the local one. Community
/// channels have language boundaries: the remote may only override the built-in entry of the
/// same language, and a missing language stays hidden, so Chinese and English users are never
/// sent to the wrong channel.
pub fn get_community_url_from_configs(
    remote_config: &Value,
    local_config: &Value,
    locale: Locale,
) -> Option<String> {
    let remote_urls = get_community_urls_from_config(remote_config);
    let local_urls = get_community_urls_from_config(local_config);
    remote_urls
        .get(locale)
        .or_else(|| local_urls.get(locale))
        .map(str::to_string)
}

/// The minimal version of a forced update, trimmed; absent when empty.
pub fn get_force_update_minimal_version_from_config(config: &Value) -> Option<String> {
    if !is_record(config) {
        return None;
    }
    let force_update = config.get("forceUpdate").filter(|value| is_record(value))?;
    match force_update.get("minimalVersion") {
        Some(Value::String(text)) if !js_trim(text).is_empty() => Some(js_trim(text).to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_chinese_ui_reads_only_the_chinese_channel() {
        let both = json!({"community_urls": {
            "zh-CN": "https://example.com/zh-community",
            "en-US": "https://example.com/en-community"
        }});
        assert_eq!(
            get_community_url_from_config(&both, Locale::ZhCn).as_deref(),
            Some("https://example.com/zh-community")
        );
        let english_only = json!({"community_urls": {"en-US": "https://example.com/en-community"}});
        assert_eq!(
            get_community_url_from_config(&english_only, Locale::ZhCn),
            None
        );
    }

    #[test]
    fn the_english_ui_reads_only_the_english_channel() {
        let both = json!({"community_urls": {
            "zh-CN": "https://example.com/zh-community",
            "en-US": "https://example.com/en-community"
        }});
        assert_eq!(
            get_community_url_from_config(&both, Locale::EnUs).as_deref(),
            Some("https://example.com/en-community")
        );
        let chinese_only = json!({"community_urls": {"zh-CN": "https://example.com/zh-community"}});
        assert_eq!(
            get_community_url_from_config(&chinese_only, Locale::EnUs),
            None
        );
        assert_eq!(
            get_community_url_from_config(&json!({}), Locale::ZhCn),
            None
        );
    }

    #[test]
    fn a_missing_remote_language_falls_back_to_the_local_entry() {
        let remote = json!({"community_urls": {"zh-CN": "https://remote.example.com/feishu"}});
        let local = json!({"community_urls": {
            "zh-CN": "https://local.example.com/feishu",
            "en-US": "https://local.example.com/discord"
        }});
        assert_eq!(
            get_community_url_from_configs(&remote, &local, Locale::EnUs).as_deref(),
            Some("https://local.example.com/discord")
        );
    }

    #[test]
    fn force_update_minimal_version() {
        assert_eq!(
            get_force_update_minimal_version_from_config(
                &json!({"forceUpdate": {"minimalVersion": " 4.0.0 "}})
            )
            .as_deref(),
            Some("4.0.0")
        );
        assert_eq!(
            get_force_update_minimal_version_from_config(&json!({})),
            None
        );
        assert_eq!(
            get_force_update_minimal_version_from_config(
                &json!({"forceUpdate": {"minimalVersion": ""}})
            ),
            None
        );
    }

    #[test]
    fn feedback_readers() {
        let config = json!({
            "feedback_url": "https://f", "feedback_api_base": "  ",
            "feedback_use_external_form": "true"
        });
        assert_eq!(
            get_feedback_url_from_config(&config).as_deref(),
            Some("https://f")
        );
        assert_eq!(get_feedback_api_base_from_config(&config), None);
        assert!(get_feedback_use_external_form_from_config(&config));
        assert!(!get_feedback_use_external_form_from_config(
            &json!({"feedback_use_external_form": 1})
        ));
        assert!(!get_feedback_use_external_form_from_config(&json!("x")));
    }
}
