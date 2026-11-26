//! Port of `packages/shared/src/orcarouter.ts`: the OrcaRouter integration protocol (a contract
//! shared across layers).
//!
//! OrcaRouter is an OpenAI-compatible AI gateway: inference and the model catalog live under
//! `/v1` of the `api` origin; authorization and code exchange live at `/auth` and
//! `/api/v1/auth/keys` of **another** origin, `auth`. The two origins must be kept explicitly
//! apart; neither may be derived from the other by swapping the hostname or appending `/v1`.
//!
//! Pure functions and types only: no file reads, no logging, no Node-only modules, so desktop
//! (host / renderer), web and CLI reuse one implementation. `new URL` is `zc_net::url::Url`;
//! the class `OrcaScopeDowngradedError` becomes a `SharedError::Error` with that name.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

use crate::errors::SharedError;
use crate::runtime_env::EnvRecord;

/// The built-in OrcaRouter provider template id.
pub const ORCAROUTER_PROVIDER_TEMPLATE_ID: &str = "orcarouter";

/// The OAuth entry id (the same source as the provider template; the credential ends up in the
/// same provider).
pub const ORCAROUTER_OAUTH_PROVIDER_ID: &str = "orcarouter";

/// The default official authorization origin.
pub const ORCAROUTER_DEFAULT_AUTH_BASE: &str = "https://www.orcarouter.ai";

/// The default official inference / model catalog origin.
pub const ORCAROUTER_DEFAULT_API_BASE: &str = "https://api.orcarouter.ai";

/// The fixed path of the authorization page.
pub const ORCAROUTER_AUTHORIZE_PATH: &str = "/auth";

/// The fixed path of the code exchange (note: not under `/v1`).
pub const ORCAROUTER_EXCHANGE_PATH: &str = "/api/v1/auth/keys";

/// The model catalog path.
pub const ORCAROUTER_MODELS_PATH: &str = "/v1/models";

/// PKCE always uses S256.
pub const ORCAROUTER_CODE_CHALLENGE_METHOD: &str = "S256";

/// The requested scope; the `scope` of the exchange response is what was actually granted and
/// is authoritative.
pub const ORCAROUTER_REQUESTED_SCOPE: &str = "api";

/// The environment variable of a self-hosted shared origin.
pub const ORCAROUTER_BASE_URL_ENV: &str = "ORCA_BASE_URL";
/// The environment variable that overrides the authorization origin.
pub const ORCAROUTER_AUTH_BASE_URL_ENV: &str = "ORCA_AUTH_BASE_URL";
/// The environment variable that overrides the inference origin.
pub const ORCAROUTER_API_BASE_URL_ENV: &str = "ORCA_API_BASE_URL";

/// A server capability filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrcaCapability {
    /// `"chat"`
    Chat,
    /// `"embedding"`
    Embedding,
    /// `"image"`
    Image,
    /// `"video"`
    Video,
    /// `"rerank"`
    Rerank,
}

/// The default inference base (with `/v1`).
pub const ORCAROUTER_DEFAULT_API_V1_BASE: &str = "https://api.orcarouter.ai/v1";

/// The two origins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcaOrigins {
    /// The authorization origin without a trailing slash, for example
    /// `https://www.orcarouter.ai`.
    pub auth_base: String,
    /// The inference origin without a trailing slash, for example `https://api.orcarouter.ai`.
    pub api_base: String,
}

fn strip_trailing_slash(value: &str) -> &str {
    value.trim_end_matches('/')
}

fn is_loopback_host(hostname: &str) -> bool {
    let lower = hostname.to_lowercase();
    let host = lower.strip_prefix('[').unwrap_or(&lower);
    let host = host.strip_suffix(']').unwrap_or(host);
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

/// Checks and normalizes an origin.
///
/// Remote origins must use HTTPS; HTTP is only allowed for loopback, so codes and keys never
/// travel over a clear-text link.
pub fn normalize_orca_origin(value: &str, label: &str) -> Result<String, SharedError> {
    let trimmed = value.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return Err(SharedError::message(format!("{label} 不能为空")));
    }
    let Ok(mut url) = Url::parse(trimmed) else {
        return Err(SharedError::message(format!("{label} 不是合法 URL")));
    };
    if !url.username().is_empty() || !url.password().is_empty() {
        return Err(SharedError::message(format!("{label} 不允许携带用户信息")));
    }
    if url.scheme() == "http" {
        if !is_loopback_host(url.hostname()) {
            return Err(SharedError::message(format!(
                "{label} 只允许 loopback 使用 http，远端必须使用 https"
            )));
        }
    } else if url.scheme() != "https" {
        return Err(SharedError::message(format!("{label} 只支持 http(s)")));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(strip_trailing_slash(&url.href()).to_owned())
}

fn non_blank<'a>(env: &'a EnvRecord, key: &str) -> Option<&'a str> {
    env.get(key)
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|value| !value.is_empty())
}

/// Resolves the auth / api origins.
///
/// Priority: explicit `ORCA_AUTH_BASE_URL` / `ORCA_API_BASE_URL`, then `ORCA_BASE_URL` (a
/// self-hosted single origin), then the official defaults. Explicit values always win and only
/// fall back to the field of the same name; one origin is never derived from the other.
pub fn resolve_orca_origins(env: &EnvRecord) -> Result<OrcaOrigins, SharedError> {
    let shared = non_blank(env, ORCAROUTER_BASE_URL_ENV);
    let auth_base = non_blank(env, ORCAROUTER_AUTH_BASE_URL_ENV)
        .or(shared)
        .unwrap_or(ORCAROUTER_DEFAULT_AUTH_BASE);
    let api_base = non_blank(env, ORCAROUTER_API_BASE_URL_ENV)
        .or(shared)
        .unwrap_or(ORCAROUTER_DEFAULT_API_BASE);
    Ok(OrcaOrigins {
        auth_base: normalize_orca_origin(auth_base, "OrcaRouter 授权地址")?,
        api_base: normalize_orca_origin(api_base, "OrcaRouter 推理地址")?,
    })
}

/// The `/v1` inference base of an api origin.
pub fn build_orca_v1_base(api_base: &str) -> String {
    format!("{}/v1", strip_trailing_slash(api_base))
}

/// The model catalog URL of an api origin; the catalog shares the inference origin and never
/// reuses the auth origin.
pub fn build_orca_models_url(api_base: &str) -> String {
    format!("{}{ORCAROUTER_MODELS_PATH}", strip_trailing_slash(api_base))
}

/// The parameters of the authorization URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcaAuthorizeUrlInput {
    /// The auth origin.
    pub auth_base: String,
    /// The callback URL (`oob` for out-of-band).
    pub callback_url: String,
    /// The PKCE challenge.
    pub code_challenge: String,
    /// The state.
    pub state: String,
    /// The application name shown on the page.
    pub app_name: String,
    /// The scope; [`ORCAROUTER_REQUESTED_SCOPE`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// Builds the authorization URL.
///
/// `callback_url=oob` means out-of-band: the page shows the code and the user pastes it back.
/// Every flow sends S256: the page lets users choose "show code", so whenever a code may be
/// handed over by a person, S256 is required. Fails when the auth base is no URL.
pub fn build_orca_authorize_url(input: &OrcaAuthorizeUrlInput) -> Result<String, SharedError> {
    let base = Url::parse(strip_trailing_slash(&input.auth_base))
        .map_err(|_| SharedError::message("Invalid URL"))?;
    let mut url = base
        .join(ORCAROUTER_AUTHORIZE_PATH)
        .map_err(|_| SharedError::message("Invalid URL"))?;
    url.set_query_pairs(&[
        ("callback_url", input.callback_url.as_str()),
        ("code_challenge", input.code_challenge.as_str()),
        ("code_challenge_method", ORCAROUTER_CODE_CHALLENGE_METHOD),
        ("state", input.state.as_str()),
        ("app_name", input.app_name.as_str()),
        (
            "scope",
            input.scope.as_deref().unwrap_or(ORCAROUTER_REQUESTED_SCOPE),
        ),
    ]);
    Ok(url.href())
}

/// The body of the code exchange request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrcaExchangeBody {
    /// The authorization code.
    pub code: String,
    /// The PKCE verifier.
    pub code_verifier: String,
    /// Always `"S256"`.
    pub code_challenge_method: String,
}

/// The exchange request body.
pub fn build_orca_exchange_body(code: &str, code_verifier: &str) -> OrcaExchangeBody {
    OrcaExchangeBody {
        code: code.to_owned(),
        code_verifier: code_verifier.to_owned(),
        code_challenge_method: ORCAROUTER_CODE_CHALLENGE_METHOD.to_owned(),
    }
}

/// A successful exchange (the server only returns a long-lived API key, no refresh token).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcaExchangeResult {
    /// The API key.
    pub key: String,
    /// The user.
    pub user_id: String,
    /// The scope actually granted; it may be lower than the requested scope.
    pub scope: String,
    /// The raw response.
    pub raw: Value,
}

/// The granted scope does not fit the purpose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrcaScopeDowngradedError {
    /// The granted scope.
    pub granted_scope: String,
}

impl OrcaScopeDowngradedError {
    /// The class name.
    pub const NAME: &'static str = "OrcaScopeDowngradedError";
}

impl std::fmt::Display for OrcaScopeDowngradedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "OrcaRouter 只授予了 \"{}\" 范围，无法用于本用途",
            self.granted_scope
        )
    }
}

impl std::error::Error for OrcaScopeDowngradedError {}

impl From<OrcaScopeDowngradedError> for SharedError {
    fn from(error: OrcaScopeDowngradedError) -> Self {
        SharedError::Error {
            name: OrcaScopeDowngradedError::NAME.to_owned(),
            message: error.to_string(),
        }
    }
}

/// Parses the exchange response.
///
/// The `scope` of the response must be read: it is the **granted** scope, not the requested
/// one. A lower scope is a failure; "requested" never counts as "obtained".
pub fn parse_orca_exchange_result(payload: &Value) -> Result<OrcaExchangeResult, SharedError> {
    let Some(record) = payload.as_object() else {
        return Err(SharedError::message("OrcaRouter 换取响应格式无法识别"));
    };
    let text = |key: &str| {
        record
            .get(key)
            .and_then(Value::as_str)
            .map(|value| value.trim_matches(is_js_whitespace).to_owned())
            .unwrap_or_default()
    };
    let key = text("key");
    if key.is_empty() {
        return Err(SharedError::message("OrcaRouter 换取响应缺少 key"));
    }
    let scope = text("scope");
    if scope != ORCAROUTER_REQUESTED_SCOPE {
        return Err(OrcaScopeDowngradedError {
            granted_scope: if scope.is_empty() {
                "(empty)".to_owned()
            } else {
                scope
            },
        }
        .into());
    }
    Ok(OrcaExchangeResult {
        key,
        user_id: record
            .get("user_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        scope,
        raw: payload.clone(),
    })
}

/// A model catalog entry (the minimal metadata the capability filter needs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcaModelRecord {
    /// The model id.
    pub id: String,
    /// The endpoint types it supports.
    pub supported_endpoint_types: Vec<String>,
    /// The input modalities it explicitly declares; empty when undeclared, which must fail
    /// closed.
    pub input_modalities: Vec<String>,
}

fn read_string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|item| !item.trim_matches(is_js_whitespace).is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Parses a catalog entry.
///
/// Only fields that prove a capability are accepted; nothing is guessed from names.
pub fn parse_orca_model_record(payload: &Value) -> Option<OrcaModelRecord> {
    let record = payload.as_object()?;
    let id = record
        .get("id")
        .and_then(Value::as_str)
        .map(|id| id.trim_matches(is_js_whitespace))
        .unwrap_or("");
    if id.is_empty() {
        return None;
    }
    let architecture = record.get("architecture").and_then(Value::as_object);
    Some(OrcaModelRecord {
        id: id.to_owned(),
        supported_endpoint_types: read_string_array(record.get("supported_endpoint_types")),
        input_modalities: read_string_array(
            architecture.and_then(|architecture| architecture.get("input_modalities")),
        ),
    })
}

/// Whether the endpoint types include a protocol that carries text chat.
pub fn supports_text_chat(record: &OrcaModelRecord) -> bool {
    const TEXT_ENDPOINTS: [&str; 4] = ["openai", "anthropic", "gemini", "openai-response"];
    record
        .supported_endpoint_types
        .iter()
        .any(|kind| TEXT_ENDPOINTS.contains(&kind.as_str()))
}

/// Endpoints dedicated to non-text use; any of them excludes a model from chat.
const NON_TEXT_ENDPOINTS: [&str; 4] = [
    "image-generation",
    "openai-video",
    "jina-rerank",
    "embeddings",
];

fn has_non_text_endpoint(record: &OrcaModelRecord) -> bool {
    record
        .supported_endpoint_types
        .iter()
        .any(|kind| NON_TEXT_ENDPOINTS.contains(&kind.as_str()))
}

/// An input modality a chat entry may require.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrcaInputModality {
    /// `"image"`
    Image,
    /// `"audio"`
    Audio,
    /// `"video"`
    Video,
}

impl OrcaInputModality {
    fn as_str(self) -> &'static str {
        match self {
            OrcaInputModality::Image => "image",
            OrcaInputModality::Audio => "audio",
            OrcaInputModality::Video => "video",
        }
    }
}

/// Filters the catalog by capability.
///
/// - chat: must speak a text chat protocol and must not be a dedicated image generation /
///   video / rerank model; a multimodal entry also requires `input_modalities` to name the
///   uploaded modality explicitly (undeclared fails closed).
/// - embedding / image / video / rerank: only the matching endpoint counts, nothing is guessed
///   from names.
pub fn filter_orca_models(
    records: &[OrcaModelRecord],
    capability: OrcaCapability,
    required_input_modality: Option<OrcaInputModality>,
) -> Vec<OrcaModelRecord> {
    let has = |record: &OrcaModelRecord, endpoint: &str| {
        record
            .supported_endpoint_types
            .iter()
            .any(|kind| kind == endpoint)
    };
    records
        .iter()
        .filter(|record| match capability {
            OrcaCapability::Chat => {
                supports_text_chat(record)
                    && !has_non_text_endpoint(record)
                    && required_input_modality.is_none_or(|modality| {
                        record
                            .input_modalities
                            .iter()
                            .any(|declared| declared == modality.as_str())
                    })
            }
            OrcaCapability::Embedding => has(record, "embeddings"),
            OrcaCapability::Image => has(record, "image-generation"),
            OrcaCapability::Video => has(record, "openai-video"),
            OrcaCapability::Rerank => has(record, "jina-rerank"),
        })
        .cloned()
        .collect()
}

/// Reads the `data` array of a catalog response, bounded to `max_items` entries (500 by
/// default).
pub fn parse_orca_catalog(
    payload: &Value,
    max_items: Option<usize>,
) -> Result<Vec<OrcaModelRecord>, SharedError> {
    let Some(data) = payload.get("data").and_then(Value::as_array) else {
        return Err(SharedError::message(
            "OrcaRouter 模型目录响应缺少 data 数组",
        ));
    };
    Ok(data
        .iter()
        .take(max_items.unwrap_or(500))
        .filter_map(parse_orca_model_record)
        .collect())
}

/// Where a credential came from; both entries produce the same credential and downstream does
/// not care.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OrcaCredentialSource {
    /// `"api-key"`
    ApiKey,
    /// `"pkce"`
    Pkce,
}

/// An OrcaRouter credential.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcaCredential {
    /// The API key.
    pub api_key: String,
    /// Where it came from.
    pub source: OrcaCredentialSource,
    /// The scope PKCE granted; a hand-entered API key has no scope record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_scope: Option<String>,
    /// The account the credential belongs to; used to locate a 401 precisely, so an old failure
    /// cannot pollute a new login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    /// The generation: a new login must increase it, and an old response must not overwrite a
    /// newer credential.
    pub generation: u64,
}

/// Masks a secret: only the prefix and the last four characters stay; the full key is never
/// echoed.
pub fn mask_orca_secret(secret: Option<&str>) -> String {
    let value = secret
        .map(|secret| secret.trim_matches(is_js_whitespace))
        .unwrap_or("");
    if value.is_empty() {
        return String::new();
    }
    if zc_json::utf16::len(value) <= 8 {
        return "\u{2022}\u{2022}\u{2022}\u{2022}".to_owned();
    }
    format!(
        "{}\u{2026}{}",
        zc_json::utf16::slice(value, 0, 6),
        zc_json::utf16::slice_from(value, -4)
    )
}

/// A light format check only; the prefix proves nothing about validity.
pub fn looks_like_orca_api_key(value: &str) -> bool {
    value
        .trim_matches(is_js_whitespace)
        .strip_prefix("sk-orca-")
        .is_some_and(|rest| {
            rest.len() >= 6
                && rest
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn record(id: &str, endpoints: &[&str], modalities: &[&str]) -> OrcaModelRecord {
        OrcaModelRecord {
            id: id.to_owned(),
            supported_endpoint_types: endpoints.iter().map(|s| (*s).to_owned()).collect(),
            input_modalities: modalities.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn ids(records: &[OrcaModelRecord]) -> Vec<&str> {
        records.iter().map(|record| record.id.as_str()).collect()
    }

    // From test/orcarouter.test.ts.
    #[test]
    fn origins_are_independent_with_explicit_overrides_first() {
        let origins = resolve_orca_origins(&env(&[])).expect("defaults");
        assert_eq!(origins.auth_base, ORCAROUTER_DEFAULT_AUTH_BASE);
        assert_eq!(origins.api_base, ORCAROUTER_DEFAULT_API_BASE);
        assert_eq!(
            build_orca_v1_base(&origins.api_base),
            "https://api.orcarouter.ai/v1"
        );
        assert_eq!(
            build_orca_models_url(&origins.api_base),
            "https://api.orcarouter.ai/v1/models"
        );
        let explicit = resolve_orca_origins(&env(&[
            ("ORCA_AUTH_BASE_URL", "https://auth.internal.example/"),
            ("ORCA_API_BASE_URL", "https://api.internal.example/"),
            ("ORCA_BASE_URL", "https://shared.internal.example"),
        ]))
        .expect("explicit");
        assert_eq!(explicit.auth_base, "https://auth.internal.example");
        assert_eq!(explicit.api_base, "https://api.internal.example");
        let shared = resolve_orca_origins(&env(&[(
            "ORCA_BASE_URL",
            "https://shared.internal.example/",
        )]))
        .expect("shared");
        assert_eq!(shared.auth_base, "https://shared.internal.example");
        assert_eq!(shared.api_base, "https://shared.internal.example");
        let partial = resolve_orca_origins(&env(&[
            ("ORCA_BASE_URL", "https://shared.internal.example"),
            ("ORCA_API_BASE_URL", "https://api.only.example"),
        ]))
        .expect("partial");
        assert_eq!(partial.auth_base, "https://shared.internal.example");
        assert_eq!(partial.api_base, "https://api.only.example");
    }

    #[test]
    fn origins_need_https_except_loopback() {
        let message = |value: &str| {
            normalize_orca_origin(value, "Origin")
                .expect_err("rejected")
                .to_string()
        };
        assert!(message("http://evil.example").contains("loopback"));
        assert_eq!(
            normalize_orca_origin("http://127.0.0.1:8080", "Origin").expect("ok"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            normalize_orca_origin("http://localhost:5000/", "Origin").expect("ok"),
            "http://localhost:5000"
        );
        assert!(message("https://user:pass@a.example").contains("用户信息"));
        assert!(message("ftp://a.example").contains("http"));
    }

    #[test]
    fn authorize_url_uses_s256_and_no_verifier() {
        let url = build_orca_authorize_url(&OrcaAuthorizeUrlInput {
            auth_base: ORCAROUTER_DEFAULT_AUTH_BASE.to_owned(),
            callback_url: "oob".to_owned(),
            code_challenge: "CHALLENGE_VALUE".to_owned(),
            state: "STATE_VALUE".to_owned(),
            app_name: "ZCodium".to_owned(),
            scope: None,
        })
        .expect("url");
        let parsed = Url::parse(&url).expect("parses");
        assert_eq!(parsed.origin(), "https://www.orcarouter.ai");
        assert_eq!(parsed.pathname(), "/auth");
        let pairs = parsed.query_pairs();
        let get = |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(get("callback_url"), Some("oob"));
        assert_eq!(get("code_challenge_method"), Some("S256"));
        assert_eq!(get("code_challenge"), Some("CHALLENGE_VALUE"));
        assert_eq!(get("state"), Some("STATE_VALUE"));
        assert_eq!(get("scope"), Some("api"));
        assert!(!url.contains("code_verifier"));
    }

    #[test]
    fn exchange_body_and_result() {
        let body =
            serde_json::to_value(build_orca_exchange_body("CODE", "VERIFIER")).expect("json");
        let mut keys: Vec<&String> = body.as_object().expect("object").keys().collect();
        keys.sort();
        assert_eq!(keys, ["code", "code_challenge_method", "code_verifier"]);
        assert_eq!(body["code_challenge_method"], json!("S256"));
        let ok = parse_orca_exchange_result(&json!({"key": "sk-orca-abc123", "user_id": "42",
            "scope": "api"}))
        .expect("ok");
        assert_eq!(
            (ok.key.as_str(), ok.user_id.as_str(), ok.scope.as_str()),
            ("sk-orca-abc123", "42", "api")
        );
        let error = |payload: Value| {
            parse_orca_exchange_result(&payload)
                .expect_err("rejected")
                .to_string()
        };
        assert!(
            error(json!({"key": "sk-orca-abc123", "scope": "connector"})).contains("connector")
        );
        assert!(error(json!({"scope": "api"})).contains("缺少 key"));
        assert!(error(json!({"key": "k", "scope": ""})).contains("范围"));
    }

    #[test]
    fn catalog_records_fail_closed() {
        let parsed = parse_orca_model_record(&json!({"id": "openai/gpt-5.5",
            "supported_endpoint_types": ["openai", "anthropic"],
            "architecture": {"input_modalities": ["text", "image"]}}))
        .expect("parsed");
        assert_eq!(parsed.supported_endpoint_types, ["openai", "anthropic"]);
        assert_eq!(parsed.input_modalities, ["text", "image"]);
        let bare = parse_orca_model_record(&json!({"id": "orcarouter/auto"})).expect("bare");
        assert!(bare.input_modalities.is_empty() && bare.supported_endpoint_types.is_empty());
        assert_eq!(parse_orca_model_record(&json!({})), None);
        assert_eq!(parse_orca_model_record(&Value::Null), None);
        let data: Vec<Value> = (0..10).map(|i| json!({"id": format!("m/{i}")})).collect();
        assert_eq!(
            parse_orca_catalog(&json!({"data": data}), Some(3))
                .expect("ok")
                .len(),
            3
        );
        assert_eq!(
            ids(
                &parse_orca_catalog(&json!({"data": [{"id": "a"}, null, 5, {"id": "b"}]}), None)
                    .expect("ok")
            ),
            ["a", "b"]
        );
        assert!(
            parse_orca_catalog(&json!({}), None)
                .expect_err("no data")
                .to_string()
                .contains("data")
        );
    }

    #[test]
    fn capability_filters() {
        assert!(supports_text_chat(&record("a", &["openai"], &[])));
        assert!(supports_text_chat(&record("a", &["gemini"], &[])));
        assert!(!supports_text_chat(&record("a", &["embeddings"], &[])));
        let models = [
            record("text", &["openai"], &[]),
            record("vision", &["openai"], &["text", "image"]),
            record("image-gen", &["image-generation", "openai"], &[]),
            record("video", &["openai-video", "openai"], &[]),
            record("rerank", &["jina-rerank", "openai"], &[]),
            record("embed", &["embeddings"], &[]),
            record("unknown", &[], &[]),
        ];
        assert_eq!(
            ids(&filter_orca_models(&models, OrcaCapability::Chat, None)),
            ["text", "vision"]
        );
        assert_eq!(
            ids(&filter_orca_models(
                &models,
                OrcaCapability::Embedding,
                None
            )),
            ["embed"]
        );
        assert_eq!(
            ids(&filter_orca_models(&models, OrcaCapability::Image, None)),
            ["image-gen"]
        );
        assert_eq!(
            ids(&filter_orca_models(&models, OrcaCapability::Video, None)),
            ["video"]
        );
        assert_eq!(
            ids(&filter_orca_models(&models, OrcaCapability::Rerank, None)),
            ["rerank"]
        );
        let multimodal = [
            record("declared", &["openai"], &["text", "image"]),
            record("text-only", &["openai"], &["text"]),
            record("undeclared", &["openai"], &[]),
        ];
        assert_eq!(
            ids(&filter_orca_models(
                &multimodal,
                OrcaCapability::Chat,
                Some(OrcaInputModality::Image)
            )),
            ["declared"]
        );
        assert_eq!(
            ids(&filter_orca_models(&multimodal, OrcaCapability::Chat, None)),
            ["declared", "text-only", "undeclared"]
        );
    }

    #[test]
    fn secrets_are_masked_and_keys_checked() {
        assert_eq!(
            mask_orca_secret(Some("sk-orca-abcdefghijklmnop")),
            "sk-orc\u{2026}mnop"
        );
        assert_eq!(
            mask_orca_secret(Some("short")),
            "\u{2022}\u{2022}\u{2022}\u{2022}"
        );
        assert_eq!(mask_orca_secret(Some("")), "");
        assert_eq!(mask_orca_secret(None), "");
        assert!(looks_like_orca_api_key(" sk-orca-abc123 "));
        assert!(!looks_like_orca_api_key("sk-orca-abc"));
        assert!(!looks_like_orca_api_key("sk-other-abcdef"));
    }
}
