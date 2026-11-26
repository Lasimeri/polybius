//! Port of `apps/zcode-cli/packages/adapters/src/network/http-config.ts`: which proxy and which
//! extra CA bundle a request of the adapters uses (settings, `ZCODE_*` variables, the captured
//! user proxy for web fetches, `NO_PROXY` matching).
//!
//! URLs are WHATWG URLs of `zc_net::url`; `requestUrl` is the URL text (a `URL` object is its
//! `href`). `readFileSync` failures are `io::Error`s.

use std::sync::LazyLock;

use zc_net::url::Url;
use zc_regex::JsRegex;
use zc_shared::runtime_env::{
    EnvRecord, ZCODE_AGENT_CA_CERT_ENV_KEY, ZCODE_HTTP_PROXY_ENV_KEY, ZCODE_NO_PROXY_ENV_KEY,
    ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY, read_zcode_tool_env_passthrough_env,
};

/// The proxy inputs: settings and environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkProxyOptions {
    pub env: Option<EnvRecord>,
    pub http_proxy: Option<String>,
    pub no_proxy: Option<String>,
}

/// The TLS inputs: settings and environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkTlsOptions {
    pub ca_cert_file: Option<String>,
    pub env: Option<EnvRecord>,
}

/// The proxy decision of one request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkProxyResolution {
    pub no_proxy_matched: bool,
    pub proxy_source: Option<String>,
    pub proxy_url: Option<String>,
}

const CAPTURED_USER_PROXY_KEYS: [&str; 6] = [
    "https_proxy",
    "HTTPS_PROXY",
    "http_proxy",
    "HTTP_PROXY",
    "all_proxy",
    "ALL_PROXY",
];

/// The proxy URL of a request, if any.
pub fn resolve_proxy_url_for_request(
    request_url: &str,
    options: &NetworkProxyOptions,
) -> Option<String> {
    resolve_proxy_for_request(request_url, options).proxy_url
}

/// The proxy of a web fetch: like [`resolve_proxy_for_request`], with the captured user proxy as
/// the last fallback.
pub fn resolve_web_fetch_proxy_for_request(
    request_url: &str,
    options: &NetworkProxyOptions,
) -> NetworkProxyResolution {
    resolve_proxy_for_request_internal(request_url, options, true)
}

/// The proxy of a request: `NO_PROXY`, then the settings, then `ZCODE_HTTP_PROXY`.
pub fn resolve_proxy_for_request(
    request_url: &str,
    options: &NetworkProxyOptions,
) -> NetworkProxyResolution {
    resolve_proxy_for_request_internal(request_url, options, false)
}

fn resolve_proxy_for_request_internal(
    request_url: &str,
    options: &NetworkProxyOptions,
    use_captured_user_proxy_fallback: bool,
) -> NetworkProxyResolution {
    let Some(url) = safe_url(request_url).filter(Url::is_http) else {
        return NetworkProxyResolution::default();
    };

    if should_bypass_proxy(&url, read_explicit_no_proxy_value(options).as_deref()) {
        return NetworkProxyResolution {
            no_proxy_matched: true,
            ..Default::default()
        };
    }

    if let Some(explicit_proxy) = normalize_proxy_url(options.http_proxy.as_deref()) {
        return NetworkProxyResolution {
            no_proxy_matched: false,
            proxy_source: Some("network.httpProxy".to_string()),
            proxy_url: Some(explicit_proxy),
        };
    }

    let empty = EnvRecord::new();
    let env = options.env.as_ref().unwrap_or(&empty);
    let candidates = [(
        format!("env:{ZCODE_HTTP_PROXY_ENV_KEY}"),
        env.get(ZCODE_HTTP_PROXY_ENV_KEY),
    )];
    for (source, candidate) in candidates {
        if let Some(proxy_url) = normalize_proxy_url(candidate.map(String::as_str)) {
            return NetworkProxyResolution {
                no_proxy_matched: false,
                proxy_source: Some(source),
                proxy_url: Some(proxy_url),
            };
        }
    }

    if !use_captured_user_proxy_fallback {
        return NetworkProxyResolution::default();
    }

    let captured_no_proxy = read_captured_user_no_proxy(env);
    if should_bypass_proxy(&url, captured_no_proxy.as_deref()) {
        return NetworkProxyResolution {
            no_proxy_matched: true,
            ..Default::default()
        };
    }

    if let Some((key, proxy_url)) = read_captured_user_proxy(env) {
        return NetworkProxyResolution {
            no_proxy_matched: false,
            proxy_source: Some(format!("env:{ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY}.{key}")),
            proxy_url: Some(proxy_url),
        };
    }
    NetworkProxyResolution::default()
}

/// The extra CA bundle file: the settings, then `ZCODE_AGENT_CA_CERT`.
pub fn resolve_tls_ca_cert_file(options: &NetworkTlsOptions) -> Option<String> {
    let candidates = [
        options.ca_cert_file.as_deref(),
        options
            .env
            .as_ref()
            .and_then(|env| env.get(ZCODE_AGENT_CA_CERT_ENV_KEY))
            .map(String::as_str),
    ];
    candidates.into_iter().find_map(normalize_path_like)
}

/// The bytes of the extra CA bundle, if one is configured.
pub fn load_tls_ca_certificates(options: &NetworkTlsOptions) -> std::io::Result<Option<Vec<u8>>> {
    let Some(ca_cert_file) = resolve_tls_ca_cert_file(options) else {
        return Ok(None);
    };
    std::fs::read(ca_cert_file).map(Some)
}

fn read_explicit_no_proxy_value(options: &NetworkProxyOptions) -> Option<String> {
    normalize_path_like(options.no_proxy.as_deref()).or_else(|| {
        normalize_path_like(
            options
                .env
                .as_ref()
                .and_then(|env| env.get(ZCODE_NO_PROXY_ENV_KEY))
                .map(String::as_str),
        )
    })
}

fn read_captured_user_proxy(env: &EnvRecord) -> Option<(&'static str, String)> {
    let captured = read_zcode_tool_env_passthrough_env(env);
    CAPTURED_USER_PROXY_KEYS.iter().find_map(|key| {
        normalize_proxy_url(captured.get(*key).map(String::as_str))
            .map(|proxy_url| (*key, proxy_url))
    })
}

fn read_captured_user_no_proxy(env: &EnvRecord) -> Option<String> {
    let captured = read_zcode_tool_env_passthrough_env(env);
    normalize_path_like(captured.get("no_proxy").map(String::as_str))
        .or_else(|| normalize_path_like(captured.get("NO_PROXY").map(String::as_str)))
}

static SCHEME: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[a-z][a-z0-9+.-]*:\\/\\/", "i").expect("the scheme pattern is valid")
});

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn normalize_proxy_url(value: Option<&str>) -> Option<String> {
    let trimmed = js_trim(value?);
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if SCHEME.is_match(trimmed) {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    Url::parse(&candidate).ok().map(|url| url.href())
}

fn normalize_path_like(value: Option<&str>) -> Option<String> {
    let trimmed = js_trim(value?);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn safe_url(value: &str) -> Option<Url> {
    Url::parse(value).ok()
}

fn should_bypass_proxy(url: &Url, no_proxy: Option<&str>) -> bool {
    let host = normalize_no_proxy_host(url.hostname());
    let Some(no_proxy) = no_proxy.filter(|no_proxy| !no_proxy.is_empty()) else {
        return false;
    };
    if host.is_empty() {
        return false;
    }

    let port = url.port().map(|port| port.to_string()).unwrap_or_else(|| {
        if url.scheme() == "https" {
            "443".to_string()
        } else {
            "80".to_string()
        }
    });
    for raw_token in no_proxy.split(',') {
        let Some((token_host, token_port)) = parse_no_proxy_token(raw_token) else {
            continue;
        };
        if token_host == "*" {
            return true;
        }
        if token_port
            .as_ref()
            .is_some_and(|token_port| *token_port != port)
        {
            continue;
        }
        if matches_no_proxy_host(&host, &token_host) {
            return true;
        }
    }
    false
}

fn parse_no_proxy_token(raw_token: &str) -> Option<(String, Option<String>)> {
    let trimmed = js_trim(raw_token).to_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "*" {
        return Some(("*".to_string(), None));
    }

    if trimmed.contains("://") {
        let parsed = safe_url(&trimmed)?;
        return Some((
            normalize_no_proxy_host(parsed.hostname()),
            parsed.port().map(|port| port.to_string()),
        ));
    }

    // `trimmed.slice(1, trimmed.indexOf("]"))`: without a `]` the slice ends one before the end.
    let without_brackets = if trimmed.starts_with('[') {
        let end = trimmed.find(']').unwrap_or(trimmed.len().saturating_sub(1));
        trimmed.get(1..end).unwrap_or("").to_string()
    } else {
        String::new()
    };
    if !without_brackets.is_empty() {
        return Some((normalize_no_proxy_host(&without_brackets), None));
    }

    let separator_index = trimmed.rfind(':');
    let has_port =
        separator_index.is_some_and(|index| index > 0 && trimmed.find(':') == Some(index));
    let (true, Some(separator_index)) = (has_port, separator_index) else {
        return Some((normalize_no_proxy_host(&trimmed), None));
    };
    Some((
        normalize_no_proxy_host(&trimmed[..separator_index]),
        Some(trimmed[separator_index + 1..].to_string()),
    ))
}

fn normalize_no_proxy_host(value: &str) -> String {
    let trimmed = js_trim(value);
    let without_open = trimmed.strip_prefix('[').unwrap_or(trimmed);
    let without_close = without_open.strip_suffix(']').unwrap_or(without_open);
    without_close
        .strip_suffix('.')
        .unwrap_or(without_close)
        .to_lowercase()
}

fn matches_no_proxy_host(host: &str, pattern: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix("*.") {
        return host == suffix || host.ends_with(&format!(".{suffix}"));
    }
    if let Some(suffix) = pattern.strip_prefix('.') {
        return host == suffix || host.ends_with(&format!(".{suffix}"));
    }
    host == pattern || host.ends_with(&format!(".{pattern}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Option<EnvRecord> {
        Some(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        )
    }

    #[test]
    fn explicit_proxy_then_environment_then_nothing() {
        let options = NetworkProxyOptions {
            env: env(&[(ZCODE_HTTP_PROXY_ENV_KEY, "envproxy:3128")]),
            http_proxy: Some(" proxy.local:8080 ".into()),
            no_proxy: Some("internal.example, [::1], localhost:8080".into()),
        };
        let resolution = resolve_proxy_for_request("https://api.example.com/v1", &options);
        assert_eq!(
            resolution.proxy_url.as_deref(),
            Some("http://proxy.local:8080/")
        );
        assert_eq!(
            resolution.proxy_source.as_deref(),
            Some("network.httpProxy")
        );
        assert!(
            resolve_proxy_for_request("https://a.internal.example/", &options).no_proxy_matched
        );
        assert!(resolve_proxy_for_request("http://localhost:8080/", &options).no_proxy_matched);
        assert!(!resolve_proxy_for_request("http://localhost:9090/", &options).no_proxy_matched);
        assert!(resolve_proxy_for_request("http://[::1]/", &options).no_proxy_matched);
        let from_env = resolve_proxy_for_request(
            "http://x.com/",
            &NetworkProxyOptions {
                http_proxy: None,
                ..options.clone()
            },
        );
        assert_eq!(
            from_env.proxy_source.as_deref(),
            Some("env:ZCODE_HTTP_PROXY")
        );
        assert_eq!(resolve_proxy_url_for_request("file:///x", &options), None);
    }

    #[test]
    fn web_fetch_falls_back_to_the_captured_user_proxy() {
        let options = NetworkProxyOptions {
            env: env(&[(
                ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY,
                r#"{"HTTPS_PROXY":"http://user:3128","NO_PROXY":"*.corp"}"#,
            )]),
            ..Default::default()
        };
        let resolution = resolve_web_fetch_proxy_for_request("https://example.org/", &options);
        assert_eq!(resolution.proxy_url.as_deref(), Some("http://user:3128/"));
        assert_eq!(
            resolution.proxy_source.as_deref(),
            Some("env:ZCODE_TOOL_ENV_PASSTHROUGH_JSON.HTTPS_PROXY")
        );
        assert!(
            resolve_web_fetch_proxy_for_request("https://git.corp/", &options).no_proxy_matched
        );
        assert_eq!(
            resolve_proxy_for_request("https://example.org/", &options).proxy_url,
            None
        );
    }

    #[test]
    fn ca_file_resolution() {
        assert_eq!(
            resolve_tls_ca_cert_file(&NetworkTlsOptions {
                ca_cert_file: Some("  ".into()),
                env: env(&[(ZCODE_AGENT_CA_CERT_ENV_KEY, "/ca.pem")])
            }),
            Some("/ca.pem".to_string())
        );
        assert_eq!(
            load_tls_ca_certificates(&NetworkTlsOptions::default()).expect("no file"),
            None
        );
    }
}
