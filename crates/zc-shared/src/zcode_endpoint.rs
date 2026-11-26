//! Port of `packages/shared/src/zcodeEndpoint.ts`: the product endpoint origins (ZCode,
//! BigModel, Z.ai OAuth and business), their environment overrides and the URLs derived from
//! them.
//!
//! Differences from the TypeScript:
//! - `new URL` is `zc_net::url::Url`; a parse failure is `SharedError::Error` named
//!   `TypeError` with the parser's message, and the functions that can throw return `Result`.
//! - The `Runtime*Env` records are [`EnvRecord`] (`process.env`-like maps); an absent key and a
//!   key holding `undefined` are the same.
//! - `rewriteZCodeEndpointUrl(input: string | URL)` takes and returns a string.

use std::sync::LazyLock;

use zc_json::number::is_js_whitespace;
use zc_net::url::Url;
use zc_regex::JsRegex;

use crate::env::ZCodeEnv;
use crate::errors::SharedError;
use crate::runtime_env::EnvRecord;

/// The production ZCode origin.
pub const DEFAULT_ZCODE_ENDPOINT_ORIGIN: &str = "https://zcode.z.ai";
/// The test ZCode origin.
pub const TEST_ZCODE_ENDPOINT_ORIGIN: &str = "https://zcode.z.ai";
/// The origin of the local Coding Plan webview.
pub const CODING_PLAN_LOCAL_WEBVIEW_ORIGIN: &str = "http://localhost:3000";
/// The production BigModel API origin.
pub const DEFAULT_BIGMODEL_API_ORIGIN: &str = "https://bigmodel.cn";
/// The test BigModel API origin.
pub const TEST_BIGMODEL_API_ORIGIN: &str = "https://bigmodel.cn";
/// The production Z.ai OAuth origin.
pub const DEFAULT_ZAI_OAUTH_ORIGIN: &str = "https://chat.z.ai";
/// The test Z.ai OAuth origin.
pub const TEST_ZAI_OAUTH_ORIGIN: &str = "https://chat.z.ai";
/// The production Z.ai business base URL.
pub const DEFAULT_ZAI_BUSINESS_BASE_URL: &str = "https://api.z.ai";
/// The test Z.ai business base URL.
pub const TEST_ZAI_BUSINESS_BASE_URL: &str = "https://api.z.ai";
/// The production Z.ai OAuth client id.
pub const DEFAULT_ZAI_OAUTH_CLIENT_ID: &str = "client_P8X5CMWmlaRO9gyO-KSqtg";
/// The test Z.ai OAuth client id.
pub const TEST_ZAI_OAUTH_CLIENT_ID: &str = "client_P8X5CMWmlaRO9gyO-KSqtg";
/// The default relay WebSocket URL of web remote control.
pub const DEFAULT_WEB_REMOTE_CONTROL_RELAY_WS_URL: &str = "wss://zcode.z.ai/api/v1/remote/ws2";
/// The first app version that opens the v4 remote page.
pub const WEB_REMOTE_CONTROL_V4_MIN_APP_VERSION: &str = "3.4.0";

/// The options of [`build_zcode_endpoint_urls`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BuildZCodeEndpointUrlsOptions<'a> {
    /// The app version.
    pub app_version: Option<&'a str>,
}

fn regex(source: &str) -> JsRegex {
    JsRegex::new(source, "").expect("the constant pattern is a valid JavaScript expression")
}

static SEMVER: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([^+]+))?(?:\+(.+))?$"));
static IDENTIFIER: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^[0-9A-Za-z-]+$"));
static NUMERIC: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^\d+$"));
static CANONICAL_NUMERIC: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^(0|[1-9]\d*)$"));

fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

fn is_web_remote_control_v4_app_version(app_version: Option<&str>) -> bool {
    let Some(app_version) = app_version.filter(|version| !version.is_empty()) else {
        return false;
    };

    // zcodeEndpoint is imported directly by the Vite configuration at Node load time and cannot
    // depend on a source-level `.js` runtime import. Only the fixed stable threshold is compared
    // here; prereleases above 3.4.0 still meet it, prereleases of 3.4.0 itself do not.
    let trimmed = js_trim(app_version);
    let normalized_version = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let Some(found) = SEMVER.captures(normalized_version) else {
        return false;
    };

    let prerelease_identifiers: Option<Vec<&str>> =
        found.get(4).map(|part| part.as_str().split('.').collect());
    let has_valid_prerelease = prerelease_identifiers.as_ref().is_none_or(|identifiers| {
        identifiers.iter().all(|identifier| {
            IDENTIFIER.is_match(identifier)
                && (!NUMERIC.is_match(identifier) || CANONICAL_NUMERIC.is_match(identifier))
        })
    });
    let has_valid_build = found.get(5).is_none_or(|part| {
        part.as_str()
            .split('.')
            .all(|identifier| IDENTIFIER.is_match(identifier))
    });
    if !has_valid_prerelease || !has_valid_build {
        return false;
    }

    let version_parts: Vec<f64> = (1..=3)
        .map(|index| {
            found.get(index).map_or(f64::NAN, |part| {
                zc_json::number::parse_js_number(part.as_str())
            })
        })
        .collect();
    let floor_parts: Vec<f64> = WEB_REMOTE_CONTROL_V4_MIN_APP_VERSION
        .split('.')
        .map(zc_json::number::parse_js_number)
        .collect();
    for (version, floor) in version_parts.iter().zip(&floor_parts) {
        if version != floor {
            return version > floor;
        }
    }

    prerelease_identifiers.is_none()
}

/// The URLs derived from one ZCode origin.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeEndpointUrls {
    /// The origin.
    pub origin: String,
    /// The API base URL.
    pub api_base_url: String,
    /// The remote page URL.
    pub remote_url: String,
    /// The web remote callback URL.
    pub web_remote_callback_url: String,
    /// The web share callback URL.
    pub web_share_callback_url: String,
    /// The relay WebSocket URL.
    pub relay_ws_url: String,
    /// The OpenAI-compatible base URL of the ZCode plan.
    pub zcode_plan_open_ai_base_url: String,
    /// The Anthropic-compatible base URL of the ZCode plan.
    pub zcode_plan_anthropic_base_url: String,
    /// The current billing URL of the ZCode plan.
    pub zcode_plan_billing_current_url: String,
    /// The balance URL of the ZCode plan.
    pub zcode_plan_billing_balance_url: String,
}

/// The environment read by the ZCode endpoint resolution (`ZCODE_ENV`, `ZCODE_BASE_URL`,
/// `ZCODE_ENDPOINT_ORIGIN`, `ZCODE_TEST_BASE_URL`, `ZCODE_PRODUCTION_BASE_URL`).
pub type RuntimeZCodeEndpointEnv = EnvRecord;
/// The environment read by the BigModel API resolution (`ZCODE_ENV`, `BIGMODEL_API_BASE_URL`,
/// `BIGMODEL_TEST_API_BASE_URL`, `BIGMODEL_PRODUCTION_API_BASE_URL`).
pub type RuntimeBigModelApiEnv = EnvRecord;
/// The environment read by the Z.ai endpoint resolution (`ZCODE_ENV`, `ZAI_OAUTH_ORIGIN`,
/// `ZAI_TEST_OAUTH_ORIGIN`, `ZAI_PRODUCTION_OAUTH_ORIGIN`, `ZAI_BUSINESS_BASE_URL`,
/// `ZAI_TEST_BUSINESS_BASE_URL`, `ZAI_PRODUCTION_BUSINESS_BASE_URL`, `ZAI_OAUTH_CLIENT_ID`,
/// `ZAI_TEST_OAUTH_CLIENT_ID`, `ZAI_PRODUCTION_OAUTH_CLIENT_ID`, `ZAI_OAUTH_APP_ID`).
pub type RuntimeZaiEndpointEnv = EnvRecord;
/// All of the above.
pub type RuntimeProductEndpointEnv = EnvRecord;

/// Every product endpoint of one environment.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProductEndpointConfig {
    /// The backend environment.
    pub zcode_env: ZCodeEnv,
    /// The ZCode origin.
    pub zcode_endpoint_origin: String,
    /// The URLs of the ZCode origin.
    pub zcode_endpoint_urls: ZCodeEndpointUrls,
    /// The Z.ai OAuth origin.
    #[serde(rename = "zaiOAuthOrigin")]
    pub zai_oauth_origin: String,
    /// The Z.ai business base URL.
    pub zai_business_base_url: String,
    /// The Z.ai OAuth client id.
    #[serde(rename = "zaiOAuthClientId")]
    pub zai_oauth_client_id: String,
    /// The BigModel API origin.
    pub big_model_api_origin: String,
}

fn read_runtime_env_value(env: &EnvRecord, key: &str) -> Option<String> {
    let value = js_trim(env.get(key)?);
    (!value.is_empty()).then(|| value.to_string())
}

fn read_runtime_zcode_env_scoped_value(
    env: &EnvRecord,
    zcode_env: ZCodeEnv,
    test_key: &str,
    production_key: &str,
) -> Option<String> {
    read_runtime_env_value(
        env,
        if zcode_env == ZCodeEnv::Production {
            production_key
        } else {
            test_key
        },
    )
}

fn parse_url(input: &str) -> Result<Url, SharedError> {
    Url::parse(input).map_err(|error| SharedError::Error {
        name: "TypeError".to_string(),
        message: error.to_string(),
    })
}

/// `normalizeZCodeEndpointOrigin`: the origin of an http(s) URL.
pub fn normalize_zcode_endpoint_origin(value: &str) -> Result<String, SharedError> {
    let trimmed = js_trim(value);
    if trimmed.is_empty() {
        return Err(SharedError::message("ZCode endpoint origin is empty"));
    }

    let parsed = parse_url(trimmed)?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err(SharedError::message(
            "ZCode endpoint origin must use http or https",
        ));
    }
    Ok(parsed.origin())
}

fn is_loopback_hostname(hostname: &str) -> bool {
    hostname == "localhost" || hostname == "127.0.0.1" || hostname == "::1"
}

/// The options of [`is_trusted_coding_plan_webview_origin`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrustedCodingPlanWebviewOriginOptions {
    /// Whether the e2e store bridge is enabled (trusts any loopback origin).
    pub e2e_store_bridge_enabled: Option<bool>,
}

/// `isTrustedCodingPlanWebviewOrigin`.
pub fn is_trusted_coding_plan_webview_origin(
    value: Option<&str>,
    options: Option<TrustedCodingPlanWebviewOriginOptions>,
) -> bool {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return false;
    };
    let Ok(origin) = normalize_zcode_endpoint_origin(value) else {
        return false;
    };
    if origin == DEFAULT_ZCODE_ENDPOINT_ORIGIN
        || origin == TEST_ZCODE_ENDPOINT_ORIGIN
        || origin == CODING_PLAN_LOCAL_WEBVIEW_ORIGIN
    {
        return true;
    }
    let Ok(parsed) = parse_url(&origin) else {
        return false;
    };
    options.and_then(|options| options.e2e_store_bridge_enabled) == Some(true)
        && is_loopback_hostname(parsed.hostname())
}

/// The options of [`resolve_zcode_endpoint_origin`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResolveZCodeEndpointOriginOptions<'a> {
    /// The backend environment (default `test`).
    pub env: Option<ZCodeEnv>,
    /// The origin configured by the environment.
    pub env_base_origin: Option<&'a str>,
    /// The origin set in the settings (ignored in production).
    pub override_origin: Option<&'a str>,
}

/// `resolveZCodeEndpointOrigin`.
pub fn resolve_zcode_endpoint_origin(
    options: Option<ResolveZCodeEndpointOriginOptions<'_>>,
) -> Result<String, SharedError> {
    let options = options.unwrap_or_default();
    let env = options.env.unwrap_or(ZCodeEnv::Test);
    let env_base_origin = options
        .env_base_origin
        .map(js_trim)
        .filter(|v| !v.is_empty());
    if env == ZCodeEnv::Production {
        return match env_base_origin {
            Some(origin) => normalize_zcode_endpoint_origin(origin),
            None => Ok(DEFAULT_ZCODE_ENDPOINT_ORIGIN.to_string()),
        };
    }

    if let Some(override_origin) = options
        .override_origin
        .map(js_trim)
        .filter(|v| !v.is_empty())
    {
        return normalize_zcode_endpoint_origin(override_origin);
    }

    match env_base_origin {
        Some(origin) => normalize_zcode_endpoint_origin(origin),
        None => Ok(TEST_ZCODE_ENDPOINT_ORIGIN.to_string()),
    }
}

/// `resolveRuntimeZCodeEnv`.
pub fn resolve_runtime_zcode_env(env: &RuntimeZCodeEndpointEnv) -> ZCodeEnv {
    // A standalone CLI or service test without an injected ZCODE_ENV defaults to the
    // production domain; the desktop test package sends ZCODE_ENV=test explicitly.
    let is_test = env
        .get("ZCODE_ENV")
        .is_some_and(|value| js_trim(value).to_lowercase() == "test");
    if is_test {
        ZCodeEnv::Test
    } else {
        ZCodeEnv::Production
    }
}

/// `resolveRuntimeZCodeEndpointOrigin`.
pub fn resolve_runtime_zcode_endpoint_origin(
    env: &RuntimeZCodeEndpointEnv,
    override_origin: Option<&str>,
) -> Result<String, SharedError> {
    let zcode_env = resolve_runtime_zcode_env(env);
    let scoped_base_origin = if zcode_env == ZCodeEnv::Production {
        read_runtime_env_value(env, "ZCODE_PRODUCTION_BASE_URL")
    } else {
        read_runtime_env_value(env, "ZCODE_TEST_BASE_URL")
    };
    let env_base_origin = read_runtime_env_value(env, "ZCODE_BASE_URL")
        .or_else(|| read_runtime_env_value(env, "ZCODE_ENDPOINT_ORIGIN"))
        .or(scoped_base_origin);

    resolve_zcode_endpoint_origin(Some(ResolveZCodeEndpointOriginOptions {
        env: Some(zcode_env),
        env_base_origin: env_base_origin.as_deref(),
        override_origin,
    }))
}

/// `buildRuntimeZCodeEndpointUrls`.
pub fn build_runtime_zcode_endpoint_urls(
    env: &RuntimeZCodeEndpointEnv,
) -> Result<ZCodeEndpointUrls, SharedError> {
    build_zcode_endpoint_urls(&resolve_runtime_zcode_endpoint_origin(env, None)?, None)
}

fn normalize_path(path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

/// `buildRuntimeZCodeApiUrl`.
pub fn build_runtime_zcode_api_url(
    env: &RuntimeZCodeEndpointEnv,
    path: &str,
) -> Result<String, SharedError> {
    Ok(format!(
        "{}{}",
        resolve_runtime_zcode_endpoint_origin(env, None)?,
        normalize_path(path)
    ))
}

/// The options of [`resolve_web_remote_control_relay_ws_url`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResolveWebRemoteControlRelayWsUrlOptions<'a> {
    /// The endpoint origin (default [`DEFAULT_ZCODE_ENDPOINT_ORIGIN`]).
    pub endpoint_origin: Option<&'a str>,
    /// An explicit relay URL that wins.
    pub override_url: Option<&'a str>,
}

/// `resolveWebRemoteControlRelayWsUrl`.
pub fn resolve_web_remote_control_relay_ws_url(
    options: Option<ResolveWebRemoteControlRelayWsUrlOptions<'_>>,
) -> Result<String, SharedError> {
    let options = options.unwrap_or_default();
    if let Some(override_url) = options.override_url.map(js_trim).filter(|v| !v.is_empty()) {
        return Ok(override_url.to_string());
    }

    let endpoint_origin = options
        .endpoint_origin
        .map(js_trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(DEFAULT_ZCODE_ENDPOINT_ORIGIN);
    let origin = parse_url(&normalize_zcode_endpoint_origin(endpoint_origin)?)?;
    // `origin.protocol = https ? "wss:" : "ws:"; origin.pathname = ...`: the origin has no path,
    // query or fragment, so the result is the WebSocket scheme, the host and the path.
    let scheme = if origin.scheme() == "https" {
        "wss"
    } else {
        "ws"
    };
    let relay = parse_url(&format!("{scheme}://{}/api/v1/remote/ws2", origin.host()))?;
    Ok(relay.href())
}

/// `resolveBigModelApiOrigin`.
pub fn resolve_big_model_api_origin(env: &RuntimeBigModelApiEnv) -> Result<String, SharedError> {
    let zcode_env = resolve_runtime_zcode_env(env);
    let scoped_base_origin = if zcode_env == ZCodeEnv::Production {
        read_runtime_env_value(env, "BIGMODEL_PRODUCTION_API_BASE_URL")
    } else {
        read_runtime_env_value(env, "BIGMODEL_TEST_API_BASE_URL")
    };
    let fallback_origin = if zcode_env == ZCodeEnv::Production {
        DEFAULT_BIGMODEL_API_ORIGIN
    } else {
        TEST_BIGMODEL_API_ORIGIN
    };

    normalize_zcode_endpoint_origin(
        &read_runtime_env_value(env, "BIGMODEL_API_BASE_URL")
            .or(scoped_base_origin)
            .unwrap_or_else(|| fallback_origin.to_string()),
    )
}

/// `buildBigModelApiUrl`.
pub fn build_big_model_api_url(
    env: &RuntimeBigModelApiEnv,
    path: &str,
) -> Result<String, SharedError> {
    Ok(format!(
        "{}{}",
        resolve_big_model_api_origin(env)?,
        normalize_path(path)
    ))
}

/// `buildBigModelCodingPlanPersonalManageUrl`.
pub fn build_big_model_coding_plan_personal_manage_url(
    env: &RuntimeBigModelApiEnv,
) -> Result<String, SharedError> {
    // Fix: the BigModel Coding Plan management page must follow ZCODE_ENV; a test environment
    // that kept the hard-coded bigmodel.cn would take test accounts to the production plan page.
    build_big_model_api_url(env, "/coding-plan/personal/overview")
}

/// `buildBigModelCodingPlanTeamManageUrl`.
pub fn build_big_model_coding_plan_team_manage_url(
    env: &RuntimeBigModelApiEnv,
) -> Result<String, SharedError> {
    build_big_model_api_url(env, "/coding-plan/team/plans")
}

/// `resolveZaiOAuthOrigin`.
pub fn resolve_zai_oauth_origin(env: &RuntimeZaiEndpointEnv) -> Result<String, SharedError> {
    let zcode_env = resolve_runtime_zcode_env(env);
    let scoped_origin = read_runtime_zcode_env_scoped_value(
        env,
        zcode_env,
        "ZAI_TEST_OAUTH_ORIGIN",
        "ZAI_PRODUCTION_OAUTH_ORIGIN",
    );
    let fallback_origin = if zcode_env == ZCodeEnv::Production {
        DEFAULT_ZAI_OAUTH_ORIGIN
    } else {
        TEST_ZAI_OAUTH_ORIGIN
    };

    normalize_zcode_endpoint_origin(
        &read_runtime_env_value(env, "ZAI_OAUTH_ORIGIN")
            .or(scoped_origin)
            .unwrap_or_else(|| fallback_origin.to_string()),
    )
}

/// `resolveZaiBusinessBaseUrl`.
pub fn resolve_zai_business_base_url(env: &RuntimeZaiEndpointEnv) -> Result<String, SharedError> {
    let zcode_env = resolve_runtime_zcode_env(env);
    let scoped_origin = read_runtime_zcode_env_scoped_value(
        env,
        zcode_env,
        "ZAI_TEST_BUSINESS_BASE_URL",
        "ZAI_PRODUCTION_BUSINESS_BASE_URL",
    );
    let fallback_origin = if zcode_env == ZCodeEnv::Production {
        DEFAULT_ZAI_BUSINESS_BASE_URL
    } else {
        TEST_ZAI_BUSINESS_BASE_URL
    };

    normalize_zcode_endpoint_origin(
        &read_runtime_env_value(env, "ZAI_BUSINESS_BASE_URL")
            .or(scoped_origin)
            .unwrap_or_else(|| fallback_origin.to_string()),
    )
}

/// `resolveZaiOAuthClientId`.
pub fn resolve_zai_oauth_client_id(env: &RuntimeZaiEndpointEnv) -> String {
    let zcode_env = resolve_runtime_zcode_env(env);
    let scoped_client_id = read_runtime_zcode_env_scoped_value(
        env,
        zcode_env,
        "ZAI_TEST_OAUTH_CLIENT_ID",
        "ZAI_PRODUCTION_OAUTH_CLIENT_ID",
    );
    let fallback_client_id = if zcode_env == ZCodeEnv::Production {
        DEFAULT_ZAI_OAUTH_CLIENT_ID
    } else {
        TEST_ZAI_OAUTH_CLIENT_ID
    };

    read_runtime_env_value(env, "ZAI_OAUTH_CLIENT_ID")
        .or(scoped_client_id)
        .or_else(|| read_runtime_env_value(env, "ZAI_OAUTH_APP_ID"))
        .unwrap_or_else(|| fallback_client_id.to_string())
}

/// `buildZaiOAuthUrl`.
pub fn build_zai_oauth_url(origin: &str, path: &str) -> Result<String, SharedError> {
    Ok(format!(
        "{}{}",
        normalize_zcode_endpoint_origin(origin)?,
        normalize_path(path)
    ))
}

/// `buildRuntimeZaiOAuthUrl`.
pub fn build_runtime_zai_oauth_url(
    env: &RuntimeZaiEndpointEnv,
    path: &str,
) -> Result<String, SharedError> {
    build_zai_oauth_url(&resolve_zai_oauth_origin(env)?, path)
}

/// `buildRuntimeZaiBusinessUrl`.
pub fn build_runtime_zai_business_url(
    env: &RuntimeZaiEndpointEnv,
    path: &str,
) -> Result<String, SharedError> {
    Ok(format!(
        "{}{}",
        resolve_zai_business_base_url(env)?,
        normalize_path(path)
    ))
}

/// `resolveRuntimeProductEndpointConfig`.
pub fn resolve_runtime_product_endpoint_config(
    env: &RuntimeProductEndpointEnv,
) -> Result<RuntimeProductEndpointConfig, SharedError> {
    let zcode_env = resolve_runtime_zcode_env(env);
    let zcode_endpoint_origin = resolve_runtime_zcode_endpoint_origin(env, None)?;

    Ok(RuntimeProductEndpointConfig {
        zcode_env,
        zcode_endpoint_urls: build_zcode_endpoint_urls(&zcode_endpoint_origin, None)?,
        zcode_endpoint_origin,
        zai_oauth_origin: resolve_zai_oauth_origin(env)?,
        zai_business_base_url: resolve_zai_business_base_url(env)?,
        zai_oauth_client_id: resolve_zai_oauth_client_id(env),
        big_model_api_origin: resolve_big_model_api_origin(env)?,
    })
}

/// `buildZCodeEndpointUrls`.
pub fn build_zcode_endpoint_urls(
    origin: &str,
    options: Option<BuildZCodeEndpointUrlsOptions<'_>>,
) -> Result<ZCodeEndpointUrls, SharedError> {
    let normalized_origin = normalize_zcode_endpoint_origin(origin)?;
    let parsed = parse_url(&normalized_origin)?;
    let ws_protocol = if parsed.scheme() == "https" {
        "wss:"
    } else {
        "ws:"
    };
    let ws_origin = format!("{ws_protocol}//{}", parsed.host());
    // When the version cannot be parsed or is below the boundary, v3 is used conservatively, so
    // development builds and old clients do not reach the v4 page they are not compatible with.
    let remote_version =
        if is_web_remote_control_v4_app_version(options.unwrap_or_default().app_version) {
            "v4"
        } else {
            "v3"
        };

    Ok(ZCodeEndpointUrls {
        api_base_url: format!("{normalized_origin}/api/v1"),
        remote_url: format!("{normalized_origin}/remote/{remote_version}"),
        web_remote_callback_url: format!("{normalized_origin}/remote/v4"),
        web_share_callback_url: format!("{normalized_origin}/cn/share/callback"),
        relay_ws_url: format!("{ws_origin}/api/v1/remote/ws2"),
        zcode_plan_open_ai_base_url: format!("{normalized_origin}/api/v1/zcode-plan"),
        zcode_plan_anthropic_base_url: format!("{normalized_origin}/api/v1/zcode-plan/anthropic"),
        zcode_plan_billing_current_url: format!(
            "{normalized_origin}/api/v1/zcode-plan/billing/current"
        ),
        zcode_plan_billing_balance_url: format!(
            "{normalized_origin}/api/v1/zcode-plan/billing/balance"
        ),
        origin: normalized_origin,
    })
}

/// `rewriteZCodeEndpointUrl`: moves a URL of the default ZCode origin to `endpoint_origin`,
/// keeping path, query and fragment; any other input is returned unchanged.
pub fn rewrite_zcode_endpoint_url(
    input: &str,
    endpoint_origin: &str,
) -> Result<String, SharedError> {
    let Ok(parsed) = Url::parse(input) else {
        return Ok(input.to_string());
    };
    let source_origin = DEFAULT_ZCODE_ENDPOINT_ORIGIN;
    if parsed.origin() != source_origin {
        return Ok(input.to_string());
    }

    let target_origin = normalize_zcode_endpoint_origin(endpoint_origin)?;
    if target_origin == source_origin {
        return Ok(input.to_string());
    }

    let mut target = parse_url(&target_origin)?;
    target.set_path(parsed.pathname());
    let search = parsed.search();
    target.set_query(search.strip_prefix('?').filter(|query| !query.is_empty()));
    let hash = parsed.hash();
    target.set_fragment(
        hash.strip_prefix('#')
            .filter(|fragment| !fragment.is_empty()),
    );
    Ok(target.href())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn resolve(
        env: Option<ZCodeEnv>,
        env_base_origin: Option<&str>,
        override_origin: Option<&str>,
    ) -> String {
        resolve_zcode_endpoint_origin(Some(ResolveZCodeEndpointOriginOptions {
            env,
            env_base_origin,
            override_origin,
        }))
        .expect("valid origin")
    }

    fn remote_url(version: &str) -> String {
        build_zcode_endpoint_urls(
            "https://zcode.z.ai",
            Some(BuildZCodeEndpointUrlsOptions {
                app_version: Some(version),
            }),
        )
        .expect("valid")
        .remote_url
    }

    // From test/zcodeEndpoint.test.ts.
    #[test]
    fn origins_and_overrides() {
        assert_eq!(
            resolve(Some(ZCodeEnv::Test), None, None),
            TEST_ZCODE_ENDPOINT_ORIGIN
        );
        assert_eq!(
            resolve(Some(ZCodeEnv::Production), None, None),
            DEFAULT_ZCODE_ENDPOINT_ORIGIN
        );
        assert_eq!(
            resolve(
                Some(ZCodeEnv::Test),
                Some("https://zcode.z.ai"),
                Some("http://localhost:3030/api/v1")
            ),
            "http://localhost:3030"
        );
        assert_eq!(
            resolve(
                Some(ZCodeEnv::Test),
                None,
                Some("https://zcode.z.ai/api/v1/ignored?x=1")
            ),
            TEST_ZCODE_ENDPOINT_ORIGIN
        );
        assert_eq!(
            resolve(
                Some(ZCodeEnv::Production),
                Some("https://zcode.z.ai"),
                Some("https://zcode.z.ai")
            ),
            DEFAULT_ZCODE_ENDPOINT_ORIGIN
        );
        let error = normalize_zcode_endpoint_origin("file:///tmp/zcode").expect_err("rejected");
        assert!(error.to_string().contains("http or https"));
    }

    #[test]
    fn derived_urls_and_versions() {
        let urls = build_zcode_endpoint_urls("http://localhost:3030", None).expect("valid");
        assert_eq!(
            urls,
            ZCodeEndpointUrls {
                origin: "http://localhost:3030".to_string(),
                api_base_url: "http://localhost:3030/api/v1".to_string(),
                remote_url: "http://localhost:3030/remote/v3".to_string(),
                web_remote_callback_url: "http://localhost:3030/remote/v4".to_string(),
                web_share_callback_url: "http://localhost:3030/cn/share/callback".to_string(),
                relay_ws_url: "ws://localhost:3030/api/v1/remote/ws2".to_string(),
                zcode_plan_open_ai_base_url: "http://localhost:3030/api/v1/zcode-plan".to_string(),
                zcode_plan_anthropic_base_url: "http://localhost:3030/api/v1/zcode-plan/anthropic"
                    .to_string(),
                zcode_plan_billing_current_url:
                    "http://localhost:3030/api/v1/zcode-plan/billing/current".to_string(),
                zcode_plan_billing_balance_url:
                    "http://localhost:3030/api/v1/zcode-plan/billing/balance".to_string(),
            }
        );
        let v3 = "https://zcode.z.ai/remote/v3";
        let v4 = "https://zcode.z.ai/remote/v4";
        let cases = [
            ("3.3.9", v3),
            ("3.4.0", v4),
            ("3.4.1", v4),
            ("3.5.0-beta.1", v4),
            ("3.4.0-beta.1", v3),
            ("dev", v3),
            ("03.4.0", v3),
            ("3.4.1-alpha..1", v3),
            ("3.4.1-01", v3),
            ("v3.4.0", v4),
        ];
        for (version, expected) in cases {
            assert_eq!(remote_url(version), expected, "{version}");
        }
    }

    #[test]
    fn runtime_environment() {
        for zcode_env in ["test", "production"] {
            assert_eq!(
                build_runtime_zcode_endpoint_urls(&env(&[("ZCODE_ENV", zcode_env)]))
                    .expect("valid")
                    .zcode_plan_open_ai_base_url,
                "https://zcode.z.ai/api/v1/zcode-plan"
            );
        }
        assert_eq!(
            resolve_runtime_zcode_env(&EnvRecord::new()),
            ZCodeEnv::Production
        );
        assert_eq!(
            build_runtime_zcode_endpoint_urls(&env(&[
                ("ZCODE_ENV", "test"),
                ("ZCODE_BASE_URL", "https://zcode.z.ai/ignored/path")
            ]))
            .expect("valid")
            .zcode_plan_anthropic_base_url,
            "https://zcode.z.ai/api/v1/zcode-plan/anthropic"
        );
        let relay = |origin: Option<&str>, override_url: Option<&str>| {
            resolve_web_remote_control_relay_ws_url(Some(
                ResolveWebRemoteControlRelayWsUrlOptions {
                    endpoint_origin: origin,
                    override_url,
                },
            ))
            .expect("valid")
        };
        assert_eq!(
            relay(Some(TEST_ZCODE_ENDPOINT_ORIGIN), None),
            "wss://zcode.z.ai/api/v1/remote/ws2"
        );
        assert_eq!(
            relay(Some(DEFAULT_ZCODE_ENDPOINT_ORIGIN), None),
            DEFAULT_WEB_REMOTE_CONTROL_RELAY_WS_URL
        );
        assert_eq!(
            relay(Some("http://localhost:3030"), None),
            "ws://localhost:3030/api/v1/remote/ws2"
        );
        assert_eq!(
            relay(
                Some(TEST_ZCODE_ENDPOINT_ORIGIN),
                Some(" ws://localhost:8787/api/v1/remote/ws2 ")
            ),
            "ws://localhost:8787/api/v1/remote/ws2"
        );
        let test = env(&[("ZCODE_ENV", "test")]);
        assert_eq!(
            build_big_model_api_url(&test, "/api/biz/subscription/list").expect("valid"),
            "https://bigmodel.cn/api/biz/subscription/list"
        );
        assert_eq!(
            build_big_model_coding_plan_personal_manage_url(&test).expect("valid"),
            "https://bigmodel.cn/coding-plan/personal/overview"
        );
        assert_eq!(
            build_big_model_coding_plan_team_manage_url(&test).expect("valid"),
            "https://bigmodel.cn/coding-plan/team/plans"
        );
        assert_eq!(
            build_runtime_zcode_api_url(&test, "/api/v1/oauth/token").expect("valid"),
            "https://zcode.z.ai/api/v1/oauth/token"
        );
        assert_eq!(
            build_runtime_zai_oauth_url(&test, "/api/oauth/authorize").expect("valid"),
            "https://chat.z.ai/api/oauth/authorize"
        );
        assert_eq!(
            build_runtime_zai_business_url(&test, "/api/auth/z/login").expect("valid"),
            "https://api.z.ai/api/auth/z/login"
        );
    }

    #[test]
    fn product_config_overrides() {
        let scoped = resolve_runtime_product_endpoint_config(&env(&[
            ("ZCODE_ENV", "test"),
            ("ZCODE_TEST_BASE_URL", "https://test-zcode.example.com/path"),
            (
                "ZAI_TEST_OAUTH_ORIGIN",
                "https://test-oauth.example.com/oauth",
            ),
            (
                "ZAI_TEST_BUSINESS_BASE_URL",
                "https://test-business.example.com/api",
            ),
            ("ZAI_TEST_OAUTH_CLIENT_ID", "client_test_override"),
            (
                "BIGMODEL_TEST_API_BASE_URL",
                "https://test-bigmodel.example.com/base",
            ),
        ]))
        .expect("valid");
        assert_eq!(
            scoped.zcode_endpoint_origin,
            "https://test-zcode.example.com"
        );
        assert_eq!(scoped.zai_oauth_origin, "https://test-oauth.example.com");
        assert_eq!(
            scoped.zai_business_base_url,
            "https://test-business.example.com"
        );
        assert_eq!(scoped.zai_oauth_client_id, "client_test_override");
        assert_eq!(
            scoped.big_model_api_origin,
            "https://test-bigmodel.example.com"
        );

        let global = env(&[
            ("ZCODE_ENV", "test"),
            ("ZAI_OAUTH_ORIGIN", "https://oauth-global.example.com"),
            ("ZAI_TEST_OAUTH_ORIGIN", "https://oauth-test.example.com"),
            (
                "ZAI_BUSINESS_BASE_URL",
                "https://business-global.example.com",
            ),
            (
                "ZAI_TEST_BUSINESS_BASE_URL",
                "https://business-test.example.com",
            ),
            ("ZAI_OAUTH_CLIENT_ID", "client_global"),
            ("ZAI_TEST_OAUTH_CLIENT_ID", "client_test"),
            (
                "BIGMODEL_API_BASE_URL",
                "https://bigmodel-global.example.com",
            ),
            (
                "BIGMODEL_TEST_API_BASE_URL",
                "https://bigmodel-test.example.com",
            ),
        ]);
        assert_eq!(
            resolve_zai_oauth_origin(&global).expect("valid"),
            "https://oauth-global.example.com"
        );
        assert_eq!(
            resolve_zai_business_base_url(&global).expect("valid"),
            "https://business-global.example.com"
        );
        assert_eq!(resolve_zai_oauth_client_id(&global), "client_global");
        assert_eq!(
            resolve_big_model_api_origin(&global).expect("valid"),
            "https://bigmodel-global.example.com"
        );

        let blank = resolve_runtime_product_endpoint_config(&env(&[
            ("ZCODE_ENV", "test"),
            ("ZCODE_BASE_URL", " "),
            ("ZCODE_TEST_BASE_URL", "\t"),
            ("ZAI_OAUTH_ORIGIN", ""),
            ("ZAI_TEST_OAUTH_ORIGIN", " "),
            ("ZAI_BUSINESS_BASE_URL", " "),
            ("ZAI_TEST_BUSINESS_BASE_URL", ""),
            ("ZAI_OAUTH_CLIENT_ID", ""),
            ("ZAI_TEST_OAUTH_CLIENT_ID", " "),
            ("BIGMODEL_API_BASE_URL", " "),
            ("BIGMODEL_TEST_API_BASE_URL", ""),
        ]))
        .expect("valid");
        assert_eq!(blank.zcode_env, ZCodeEnv::Test);
        assert_eq!(blank.zcode_endpoint_origin, TEST_ZCODE_ENDPOINT_ORIGIN);
        assert_eq!(blank.zai_oauth_origin, TEST_ZAI_OAUTH_ORIGIN);
        assert_eq!(blank.zai_business_base_url, TEST_ZAI_BUSINESS_BASE_URL);
        assert_eq!(blank.zai_oauth_client_id, TEST_ZAI_OAUTH_CLIENT_ID);
        assert_eq!(blank.big_model_api_origin, TEST_BIGMODEL_API_ORIGIN);
    }

    #[test]
    fn trusted_webview_and_rewrite() {
        assert!(is_trusted_coding_plan_webview_origin(
            Some("https://zcode.z.ai/x"),
            None
        ));
        assert!(!is_trusted_coding_plan_webview_origin(
            Some("http://localhost:5173"),
            None
        ));
        assert!(is_trusted_coding_plan_webview_origin(
            Some("http://localhost:5173"),
            Some(TrustedCodingPlanWebviewOriginOptions {
                e2e_store_bridge_enabled: Some(true)
            })
        ));
        assert!(!is_trusted_coding_plan_webview_origin(
            Some("not a url"),
            None
        ));
        assert_eq!(
            rewrite_zcode_endpoint_url("https://zcode.z.ai/a/b?c=1#d", "http://localhost:3030/x")
                .expect("valid"),
            "http://localhost:3030/a/b?c=1#d"
        );
        assert_eq!(
            rewrite_zcode_endpoint_url("https://other.example/a", "http://localhost:3030")
                .expect("valid"),
            "https://other.example/a"
        );
        assert_eq!(
            rewrite_zcode_endpoint_url("not a url", "http://localhost:3030").expect("valid"),
            "not a url"
        );
    }
}
