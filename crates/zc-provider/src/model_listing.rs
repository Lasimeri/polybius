//! Port of `packages/provider/src/model-listing.ts`: the model list request of the settings
//! page ("detect available models") and the parsing of its response.
//!
//! Differences from the TypeScript: `new URL` is `zc_net::url::Url`; header records are
//! `serde_json::Map` (insertion order); the thrown `Error`s are `Err(String)` with the same
//! messages.
//!
//! NO DERIVED DEBUG: [`RemoteModelCatalogRequest`] and [`RemoteModelListRequest`] hold a key,
//! headers and an address that a user wrote. Theirs is written by hand: the key is present or
//! absent, a header is its name and the length of its value's JSON text in bytes, and the address
//! stands without its user name, its password and its query.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_net::url::{Url, address_for_message};

use crate::config::provider_config::ProviderApiType;

/// Headers for a debug text: each name with the length of its value's JSON text.
struct HeaderLengths<'a>(&'a Map<String, Value>);

impl fmt::Debug for HeaderLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(
                self.0
                    .iter()
                    .map(|(name, value)| (name, value.to_string().len())),
            )
            .finish()
    }
}

impl fmt::Debug for RemoteModelCatalogRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let api_key = if self.api_key.is_some() {
            "present"
        } else {
            "absent"
        };
        f.debug_struct("RemoteModelCatalogRequest")
            .field("api_type", &self.api_type)
            .field("base_url", &address_for_message(&self.base_url))
            .field("api_key", &format_args!("{api_key}"))
            .field("headers", &self.headers.as_ref().map(HeaderLengths))
            .finish()
    }
}

impl fmt::Debug for RemoteModelListRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteModelListRequest")
            .field("url", &address_for_message(&self.url))
            .field("headers", &HeaderLengths(&self.headers))
            .finish()
    }
}

/// The draft connection of "detect available models"; everything comes from the form draft and
/// need not be saved first.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModelCatalogRequest {
    /// The wire protocol.
    pub api_type: ProviderApiType,
    /// The base URL.
    pub base_url: String,
    /// The API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Explicit provider headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Map<String, Value>>,
}

/// One executable model list HTTP request. URL and header semantics must equal those of the
/// real model execution chain.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModelListRequest {
    /// The request URL.
    pub url: String,
    /// The request headers.
    pub headers: Map<String, Value>,
}

/// The result of one page; a `cursor` means there is a next page (the Anthropic `after`
/// cursor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModelListPage {
    /// The model ids of the page.
    pub model_ids: Vec<String>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// The outcome of a catalog detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RemoteModelCatalogResult {
    /// `{ success: true, models }`.
    Success {
        /// Always `true`.
        success: True,
        /// The detected model ids.
        models: Vec<String>,
    },
    /// `{ success: false, message }`.
    Failure {
        /// Always `false`.
        success: False,
        /// Why the detection failed.
        message: String,
    },
}

/// The literal `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct True;

impl Serialize for True {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(True)
        } else {
            Err(serde::de::Error::custom("expected true"))
        }
    }
}

/// The literal `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct False;

impl Serialize for False {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(false)
    }
}

impl<'de> Deserialize<'de> for False {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Err(serde::de::Error::custom("expected false"))
        } else {
            Ok(False)
        }
    }
}

/// Anthropic-compatible gateways read both `x-api-key` and a Bearer `Authorization`; the
/// version equals the one of the execution chain.
const ANTHROPIC_VERSION_HEADER_VALUE: &str = "2023-06-01";
const ANTHROPIC_PAGE_LIMIT: &str = "1000";

/// Builds the model list request for the provider API type.
///
/// An OpenAI-style base URL is used as it is (no `/v1` inserted); an Anthropic-style one reuses
/// the `/v1` normalization of the execution chain, otherwise "detection passes but execution
/// fails" would diverge.
pub fn build_remote_model_list_request(
    input: &RemoteModelCatalogRequest,
) -> Result<RemoteModelListRequest, String> {
    let base_url = input.base_url.trim_matches(is_js_whitespace);
    if base_url.is_empty() {
        return Err("Base URL 不能为空".to_string());
    }
    let mut url = Url::parse(base_url).map_err(|_| "Invalid URL".to_string())?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return Err(format!("Base URL 协议不受支持: {}:", url.scheme()));
    }
    let api_key = input
        .api_key
        .as_deref()
        .map(|key| key.trim_matches(is_js_whitespace))
        .filter(|key| !key.is_empty());
    match input.api_type {
        ProviderApiType::OpenaiChatCompletions | ProviderApiType::OpenaiResponses => {
            let path = format!("{}/models", url.pathname().trim_end_matches('/'));
            url.set_path(&path);
            let mut generated = Map::new();
            if let Some(api_key) = api_key {
                generated.insert(
                    "Authorization".to_string(),
                    Value::String(format!("Bearer {api_key}")),
                );
            }
            Ok(RemoteModelListRequest {
                url: url.href(),
                headers: merge_with_explicit_priority(generated, input.headers.as_ref()),
            })
        }
        ProviderApiType::AnthropicMessages => {
            let path = format!(
                "{}/models",
                normalize_anthropic_base_pathname(url.pathname())
            );
            url.set_path(&path);
            let mut pairs = url.query_pairs();
            set_search_param(&mut pairs, "limit", ANTHROPIC_PAGE_LIMIT);
            url.set_query_pairs(&pairs);
            let mut generated = Map::new();
            if let Some(api_key) = api_key {
                generated.insert("x-api-key".to_string(), Value::String(api_key.to_string()));
            }
            generated.insert(
                "anthropic-version".to_string(),
                Value::String(ANTHROPIC_VERSION_HEADER_VALUE.to_string()),
            );
            if let Some(api_key) = api_key {
                generated.insert(
                    "Authorization".to_string(),
                    Value::String(format!("Bearer {api_key}")),
                );
            }
            Ok(RemoteModelListRequest {
                url: url.href(),
                headers: merge_with_explicit_priority(generated, input.headers.as_ref()),
            })
        }
    }
}

/// `url.searchParams.set(name, value)`: the first pair of that name takes the value, later
/// ones are removed, a missing name is appended.
pub(crate) fn set_search_param(pairs: &mut Vec<(String, String)>, name: &str, value: &str) {
    let mut found = false;
    pairs.retain_mut(|(key, current)| {
        if key != name {
            return true;
        }
        if found {
            return false;
        }
        found = true;
        *current = value.to_string();
        true
    });
    if !found {
        pairs.push((name.to_string(), value.to_string()));
    }
}

/// Parses a model list response into one page. Only the standard `{ data: [...] }` shape is
/// accepted (OpenAI and Anthropic agree); a missing or non-string id is ignored; an
/// unrecognized response is an explicit error, with no second guess.
pub fn parse_remote_model_list_page(payload: &Value) -> Result<RemoteModelListPage, String> {
    let Value::Object(payload) = payload else {
        return Err("Provider 模型列表响应格式无法识别".to_string());
    };
    let Some(Value::Array(data)) = payload.get("data") else {
        return Err("Provider 模型列表响应缺少 data 数组".to_string());
    };
    let model_ids: Vec<String> = data
        .iter()
        .filter_map(|item| item.as_object().and_then(|item| item.get("id")))
        .filter_map(Value::as_str)
        .map(|id| id.trim_matches(is_js_whitespace))
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    let has_more = payload.get("has_more") == Some(&Value::Bool(true));
    let cursor = match payload.get("last_id") {
        Some(Value::String(last_id)) if has_more && !last_id.is_empty() => Some(last_id.clone()),
        _ => None,
    };
    Ok(RemoteModelListPage { model_ids, cursor })
}

/// The Anthropic SDK appends `/v1/messages` to the base URL, so a gateway root must get the
/// `/v1` prefix first.
fn normalize_anthropic_base_pathname(pathname: &str) -> String {
    let trimmed = pathname.trim_end_matches('/');
    if trimmed.to_lowercase().ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

/// Explicitly configured provider headers have the highest priority; a detection header never
/// replaces an explicit header of the same name (compared without case).
fn merge_with_explicit_priority(
    generated: Map<String, Value>,
    explicit: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let Some(explicit) = explicit else {
        return generated;
    };
    let explicit_names: Vec<String> = explicit.keys().map(|key| key.to_lowercase()).collect();
    let mut merged: Map<String, Value> = generated
        .into_iter()
        .filter(|(key, _)| !explicit_names.contains(&key.to_lowercase()))
        .collect();
    for (key, value) in explicit {
        merged.insert(key.clone(), value.clone());
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(
        api_type: ProviderApiType,
        base_url: &str,
        headers: Option<Value>,
    ) -> RemoteModelCatalogRequest {
        RemoteModelCatalogRequest {
            api_type,
            base_url: base_url.to_string(),
            api_key: Some(" sk ".to_string()),
            headers: headers.and_then(|value| value.as_object().cloned()),
        }
    }

    #[test]
    fn openai_urls_append_models_without_v1() {
        let built = build_remote_model_list_request(&request(
            ProviderApiType::OpenaiChatCompletions,
            "https://example.com/api/",
            None,
        ))
        .expect("the request builds");
        assert_eq!(built.url, "https://example.com/api/models");
        assert_eq!(json!(built.headers), json!({"Authorization": "Bearer sk"}));
    }

    #[test]
    fn anthropic_urls_gain_v1_and_limit_and_explicit_headers_win() {
        let built = build_remote_model_list_request(&request(
            ProviderApiType::AnthropicMessages,
            "https://example.com/anthropic?x=1",
            Some(json!({"X-Api-Key": "explicit"})),
        ))
        .expect("the request builds");
        assert_eq!(
            built.url,
            "https://example.com/anthropic/v1/models?x=1&limit=1000"
        );
        assert_eq!(
            serde_json::to_string(&built.headers).expect("headers encode"),
            r#"{"anthropic-version":"2023-06-01","Authorization":"Bearer sk","X-Api-Key":"explicit"}"#
        );
    }

    /// The assertions name what leaked and never show the text.
    #[test]
    fn debug_texts_hold_no_key_no_header_value_and_no_query() {
        let catalog = RemoteModelCatalogRequest {
            api_type: ProviderApiType::AnthropicMessages,
            base_url: "https://user:invented-pass@example.com/v1?t=invented-query".to_string(),
            api_key: Some("invented-key".to_string()),
            headers: json!({"X-One": "invented-value", "X-Two": {"in": "invented-value"}})
                .as_object()
                .cloned(),
        };
        let list = RemoteModelListRequest {
            url: catalog.base_url.clone(),
            headers: catalog.headers.clone().expect("the headers are an object"),
        };
        for (name, text) in [
            ("catalog", format!("{catalog:?}")),
            ("catalog, pretty", format!("{catalog:#?}")),
            ("list", format!("{list:?}")),
            ("list, pretty", format!("{list:#?}")),
        ] {
            for (what, secret) in [
                ("the key", "invented-key"),
                ("a header value", "invented-value"),
                ("the query of the address", "invented-query"),
                ("the password of the address", "invented-pass"),
            ] {
                assert!(!text.contains(secret), "{name}: {what} leaked");
            }
            assert!(text.contains("example.com/v1"), "{name}: no address");
            assert!(text.contains("\"X-One\": 16"), "{name}: no length of X-One");
            assert!(text.contains("\"X-Two\": 23"), "{name}: no length of X-Two");
        }
        assert!(
            format!("{catalog:?}").contains("api_key: present"),
            "a key that is there is not told"
        );
        let without = RemoteModelCatalogRequest {
            api_key: None,
            headers: None,
            ..catalog
        };
        assert!(
            format!("{without:?}").contains("api_key: absent, headers: None"),
            "a key or headers that are not there are not told"
        );
    }

    #[test]
    fn bad_base_urls_are_refused() {
        let blank = request(ProviderApiType::OpenaiResponses, "  ", None);
        assert_eq!(
            build_remote_model_list_request(&blank).expect_err("blank is refused"),
            "Base URL 不能为空"
        );
        let ftp = request(ProviderApiType::OpenaiResponses, "ftp://example.com", None);
        assert_eq!(
            build_remote_model_list_request(&ftp).expect_err("ftp is refused"),
            "Base URL 协议不受支持: ftp:"
        );
    }

    #[test]
    fn pages_keep_valid_ids_and_the_cursor() {
        let page = parse_remote_model_list_page(&json!({
            "data": [{"id": " a "}, {"id": 3}, {"name": "x"}, "b", {"id": ""}],
            "has_more": true,
            "last_id": "a"
        }))
        .expect("the page parses");
        assert_eq!(page.model_ids, ["a"]);
        assert_eq!(page.cursor.as_deref(), Some("a"));
        assert_eq!(
            parse_remote_model_list_page(&json!([])).expect_err("an array is refused"),
            "Provider 模型列表响应格式无法识别"
        );
        assert_eq!(
            parse_remote_model_list_page(&json!({"data": {}})).expect_err("data must be a list"),
            "Provider 模型列表响应缺少 data 数组"
        );
    }
}
