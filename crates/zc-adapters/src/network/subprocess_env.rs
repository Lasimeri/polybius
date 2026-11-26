//! Port of `apps/zcode-cli/packages/adapters/src/network/subprocess-env.ts`: the network egress
//! variables (proxy, no-proxy, CA bundle, captured user variables) of a child process
//! environment.
//!
//! The environment records are `zc_shared::runtime_env::EnvRecord` (a sorted map; child process
//! environments carry no order). `NodeJS.Platform` is the Node platform name (`"win32"`
//! compares names case-insensitively); absent, it is this process's platform.

use zc_regex::JsRegex;
use zc_shared::runtime_env::{
    EnvRecord, ZCODE_AGENT_CA_CERT_ENV_KEY, ZCODE_HTTP_PROXY_ENV_KEY, ZCODE_NO_PROXY_ENV_KEY,
    ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY, read_zcode_tool_env_passthrough_env,
};

/// The network policy of the settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkEgressEnvPolicy {
    pub ca_cert_file: Option<String>,
    pub http_proxy: Option<String>,
    pub no_proxy: Option<String>,
}

/// The options of [`apply_network_egress_env`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkEgressEnvOptions {
    pub network: Option<NetworkEgressEnvPolicy>,
    pub platform: Option<String>,
    pub source_env: Option<EnvRecord>,
    pub tool_env_passthrough: Option<bool>,
}

const ALL_PROXY_KEYS: [&str; 6] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
];
const NO_PROXY_KEYS: [&str; 2] = ["NO_PROXY", "no_proxy"];
const CA_SOURCE_KEYS: [&str; 5] = [
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
];
const CA_TARGET_KEYS: [&str; 5] = CA_SOURCE_KEYS;
const EXPLICIT_CA_SOURCE_KEYS: [&str; 1] = [ZCODE_AGENT_CA_CERT_ENV_KEY];
const EXPLICIT_NO_PROXY_SOURCE_KEYS: [&str; 1] = [ZCODE_NO_PROXY_ENV_KEY];

/// `process.platform` of this process.
pub(crate) fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// Writes the egress variables into `env` (and returns it).
pub fn apply_network_egress_env<'a>(
    env: &'a mut EnvRecord,
    options: &NetworkEgressEnvOptions,
) -> &'a mut EnvRecord {
    let platform_name = options
        .platform
        .clone()
        .unwrap_or_else(|| node_platform().to_string());
    let platform = platform_name.as_str();
    let empty = EnvRecord::new();
    let source_env = options.source_env.as_ref().unwrap_or(&empty);
    let no_policy = NetworkEgressEnvPolicy::default();
    let network = options.network.as_ref().unwrap_or(&no_policy);

    delete_env_key(env, ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY, platform);
    if options.tool_env_passthrough != Some(false) {
        apply_tool_env_passthrough_env(env, source_env, platform);
    }
    apply_proxy_env(env, source_env, network, platform);
    apply_no_proxy_env(env, source_env, network, platform);
    apply_ca_env(env, source_env, network, platform);
    env
}

fn apply_tool_env_passthrough_env(env: &mut EnvRecord, source_env: &EnvRecord, platform: &str) {
    for (key, value) in read_zcode_tool_env_passthrough_env(source_env) {
        set_env_key(env, &key, &value, platform);
    }
}

fn apply_proxy_env(
    env: &mut EnvRecord,
    source_env: &EnvRecord,
    network: &NetworkEgressEnvPolicy,
    platform: &str,
) {
    if let Some(configured_proxy) = normalize_proxy_value(network.http_proxy.as_deref()) {
        for key in ALL_PROXY_KEYS {
            set_env_key(env, key, &configured_proxy, platform);
        }
        return;
    }

    let zcode_proxy = normalize_proxy_value(
        get_first_env_value(source_env, &[ZCODE_HTTP_PROXY_ENV_KEY], platform).as_deref(),
    );
    if let Some(zcode_proxy) = zcode_proxy {
        for key in ALL_PROXY_KEYS {
            set_env_key(env, key, &zcode_proxy, platform);
        }
    }
}

fn apply_no_proxy_env(
    env: &mut EnvRecord,
    source_env: &EnvRecord,
    network: &NetworkEgressEnvPolicy,
    platform: &str,
) {
    let no_proxy = normalize_env_value(network.no_proxy.as_deref())
        .or_else(|| get_first_env_value(source_env, &EXPLICIT_NO_PROXY_SOURCE_KEYS, platform));
    let Some(no_proxy) = no_proxy.filter(|value| !value.is_empty()) else {
        return;
    };
    for key in NO_PROXY_KEYS {
        set_env_key(env, key, &no_proxy, platform);
    }
}

fn apply_ca_env(
    env: &mut EnvRecord,
    source_env: &EnvRecord,
    network: &NetworkEgressEnvPolicy,
    platform: &str,
) {
    let ca_cert_file = normalize_env_value(network.ca_cert_file.as_deref())
        .or_else(|| get_first_env_value(source_env, &EXPLICIT_CA_SOURCE_KEYS, platform));
    let Some(ca_cert_file) = ca_cert_file.filter(|value| !value.is_empty()) else {
        return;
    };
    for key in CA_TARGET_KEYS {
        set_env_key(env, key, &ca_cert_file, platform);
    }
}

fn has_scheme(value: &str) -> bool {
    static SCHEME: std::sync::LazyLock<JsRegex> = std::sync::LazyLock::new(|| {
        JsRegex::new("^[a-z][a-z0-9+.-]*:\\/\\/", "i").expect("the scheme pattern is valid")
    });
    SCHEME.is_match(value)
}

fn normalize_proxy_value(value: Option<&str>) -> Option<String> {
    let trimmed = normalize_env_value(value)?;
    if has_scheme(&trimmed) {
        Some(trimmed)
    } else {
        Some(format!("http://{trimmed}"))
    }
}

fn normalize_env_value(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim_matches(zc_json::number::is_js_whitespace);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn get_first_env_value(env: &EnvRecord, keys: &[&str], platform: &str) -> Option<String> {
    keys.iter()
        .filter_map(|key| get_env_value(env, key, platform))
        .find(|value| normalize_env_value(Some(value)).is_some())
}

fn set_env_key(env: &mut EnvRecord, key: &str, value: &str, platform: &str) {
    delete_env_key(env, key, platform);
    env.insert(key.to_string(), value.to_string());
}

fn delete_env_key(env: &mut EnvRecord, key: &str, platform: &str) {
    if platform != "win32" {
        env.remove(key);
        return;
    }
    let lower_key = key.to_lowercase();
    env.retain(|existing, _| existing.to_lowercase() != lower_key);
}

fn get_env_value(env: &EnvRecord, key: &str, platform: &str) -> Option<String> {
    if platform != "win32" {
        return env.get(key).cloned();
    }
    let lower_key = key.to_lowercase();
    env.iter()
        .find(|(candidate, _)| candidate.to_lowercase() == lower_key)
        .map(|(_, value)| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn configured_proxy_wins_and_gets_a_scheme() {
        let mut env = record(&[("ZCODE_TOOL_ENV_PASSTHROUGH_JSON", "{}"), ("PATH", "/bin")]);
        apply_network_egress_env(
            &mut env,
            &NetworkEgressEnvOptions {
                network: Some(NetworkEgressEnvPolicy {
                    http_proxy: Some(" proxy:8080 ".into()),
                    no_proxy: Some("localhost".into()),
                    ca_cert_file: None,
                }),
                platform: Some("linux".into()),
                source_env: Some(record(&[
                    (ZCODE_HTTP_PROXY_ENV_KEY, "http://other:1"),
                    (ZCODE_AGENT_CA_CERT_ENV_KEY, "/ca.pem"),
                ])),
                tool_env_passthrough: Some(false),
            },
        );
        assert_eq!(
            env.get("HTTPS_PROXY").map(String::as_str),
            Some("http://proxy:8080")
        );
        assert_eq!(
            env.get("all_proxy").map(String::as_str),
            Some("http://proxy:8080")
        );
        assert_eq!(env.get("no_proxy").map(String::as_str), Some("localhost"));
        assert_eq!(
            env.get("GIT_SSL_CAINFO").map(String::as_str),
            Some("/ca.pem")
        );
        assert!(!env.contains_key(ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY));
    }

    #[test]
    fn windows_keys_are_case_insensitive() {
        let mut env = record(&[("Http_Proxy", "x")]);
        apply_network_egress_env(
            &mut env,
            &NetworkEgressEnvOptions {
                platform: Some("win32".into()),
                source_env: Some(record(&[("zcode_http_proxy", "socks5://s:1")])),
                ..Default::default()
            },
        );
        // The lower-case spellings come last in ALL_PROXY_KEYS and replace the upper-case ones.
        assert_eq!(
            env.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["all_proxy", "http_proxy", "https_proxy"]
        );
        assert_eq!(
            env.get("http_proxy").map(String::as_str),
            Some("socks5://s:1")
        );
    }
}
