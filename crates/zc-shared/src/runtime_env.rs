//! Port of `packages/shared/src/runtimeEnv.ts`: runtime environment names, the sanitising of
//! child process environments, the tool env passthrough and the capture of the CUA broker
//! credentials.
//!
//! Differences from the TypeScript:
//! - An environment (`Record<string, string | undefined>`) is [`EnvRecord`], a `BTreeMap` of
//!   names to values; `undefined` values have no representation (an absent key means the same).
//!   The `process.env` defaults are gone: callers pass the environment they read.
//! - The process-private credential snapshot is a `Mutex` in a static.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_regex::JsRegex;

/// The variable that names the runtime environment.
pub const ZCODE_RUNTIME_ENV_KEY: &str = "ZCODE_RUNTIME_ENV";
/// The HTTP proxy of ZCode.
pub const ZCODE_HTTP_PROXY_ENV_KEY: &str = "ZCODE_HTTP_PROXY";
/// The no-proxy list of ZCode.
pub const ZCODE_NO_PROXY_ENV_KEY: &str = "ZCODE_NO_PROXY";
/// The network configuration the desktop host passes once to a desktop-attached remote server.
pub const ZCODE_REMOTE_RUNTIME_NETWORK_AUTHORITY_ENV_KEY: &str =
    "ZCODE_REMOTE_RUNTIME_NETWORK_AUTHORITY";
/// The HTTP proxy of a remote runtime.
pub const ZCODE_REMOTE_HTTP_PROXY_ENV_KEY: &str = "ZCODE_REMOTE_HTTP_PROXY";
/// The no-proxy list of a remote runtime.
pub const ZCODE_REMOTE_NO_PROXY_ENV_KEY: &str = "ZCODE_REMOTE_NO_PROXY";
/// The CA certificate of the agent.
pub const ZCODE_AGENT_CA_CERT_ENV_KEY: &str = "ZCODE_AGENT_CA_CERT";
/// The JSON of the variables passed through to tools.
pub const ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY: &str = "ZCODE_TOOL_ENV_PASSTHROUGH_JSON";
/// Desktop main passes the server's decision of this single-feature gray release to the local
/// and remote hosts.
pub const ZCODE_DESKTOP_CONTEXT_PROMPT_ENABLED_ENV: &str = "ZCODE_DESKTOP_CONTEXT_PROMPT_ENABLED";
/// Switches the product CUA helper off (`0`, `false`, `off`).
pub const ZCODE_CUA_PRODUCT_HELPER_ENV_KEY: &str = "ZCODE_CUA_PRODUCT_HELPER";
/// The socket of the CUA permission broker.
pub const ZCODE_CUA_BROKER_SOCKET_ENV_KEY: &str = "ZCODE_CUA_PERMISSION_BROKER_SOCKET";
/// Shared node_repl host marker; unlike the broker bearer values it is not a secret.
pub const ZCODE_CUA_NODE_REPL_HOST_ENV_KEY: &str = "ZCODE_CUA_NODE_REPL_HOST";
/// One-knob local-development bundle. Setting ZCODE_CUA_DEV_MODE implies the internal feature
/// flag (below) plus the local-helper relaxations wired in packages/services (unsigned or
/// unauthenticated local helper, dev install variant, "Dev.app" naming). It exists so a developer
/// can launch the full local CUA loop with a single variable instead of the historical four.
/// These switches only work in unpackaged local builds; release desktop and helper bundles turn
/// them off at compile time and delete them at the main-to-host boundary, so they cannot
/// override a signed release at run time.
pub const ZCODE_CUA_DEV_MODE_ENV_KEY: &str = "ZCODE_CUA_DEV_MODE";

/// The runtime environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeRuntimeEnv {
    /// `"development"`
    Development,
    /// `"production"`
    Production,
    /// `"test"`
    Test,
}

/// An environment: variable names and values.
pub type EnvRecord = BTreeMap<String, String>;

fn normalized_env_value(env: &EnvRecord, key: &str) -> Option<String> {
    env.get(key)
        .map(|value| value.trim_matches(is_js_whitespace).to_lowercase())
}

/// Whether `ZCODE_CUA_DEV_MODE` is `1`, `true` or `on` (any case, surrounding space ignored).
pub fn is_cua_dev_mode_requested(env: &EnvRecord) -> bool {
    matches!(
        normalized_env_value(env, ZCODE_CUA_DEV_MODE_ENV_KEY).as_deref(),
        Some("1" | "true" | "on")
    )
}

/// Whether the internal CUA feature is on.
pub fn is_zcode_cua_internal_feature_enabled(env: &EnvRecord) -> bool {
    // CUA now ships in the release by default (plugin staged, helper enabled), so no explicit
    // flag is needed any more. DEV_MODE still implies it (one switch for development), and
    // PRODUCT_HELPER=0/off/false turns it off explicitly.
    if is_cua_dev_mode_requested(env) {
        return true;
    }
    !matches!(
        normalized_env_value(env, ZCODE_CUA_PRODUCT_HELPER_ENV_KEY).as_deref(),
        Some("0" | "false" | "off")
    )
}

const SANITIZED_RUNTIME_ENV_KEYS: [&str; 37] = [
    "NODE_ENV",
    "ELECTRON_RUN_AS_NODE",
    "NODE_NO_WARNINGS",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
    ZCODE_REMOTE_RUNTIME_NETWORK_AUTHORITY_ENV_KEY,
    ZCODE_REMOTE_HTTP_PROXY_ENV_KEY,
    ZCODE_REMOTE_NO_PROXY_ENV_KEY,
    // The CUA broker socket is connection material meant only for the target zcode-cua MCP
    // server (desktop or CLI inject it into that server's env when they resolve it). It must
    // never leak with the global agent env to other MCP servers, Bash or tool children: a
    // malicious MCP server in the same agent, or a command triggered by prompt injection, could
    // drive the authorised helper directly (confused deputy). It is removed from every child env
    // here; the targeted env of the zcode-cua server is spread after buildMcpStdioEnv, so it
    // still gets it (see StdioClientTransport of adapters/mcp).
    ZCODE_CUA_BROKER_SOCKET_ENV_KEY,
    // The legacy bearer token: the current broker uses identity mode (socket plus authority, no
    // password, see captureZCodeCuaBrokerCredentials), and this process neither creates nor
    // consumes it any more. It is still removed, because the user's machine may run an older
    // helper that accepts bearer tokens; if the variable leaked with the global agent env to
    // another MCP server or Bash child, the same confused deputy would exist. Removing an unused
    // key costs nothing.
    "ZCODE_CUA_PERMISSION_BROKER_TOKEN",
    "ZCODE_CUA_PERMISSION_BROKER_REFRESH_MARKER",
    "ZCODE_CUA_PLUGIN_AUTHORITY",
    // The audited edition no longer captures telemetry configuration; the old variables are
    // still removed so no credential leaks to Bash or MCP children.
    "OTEL_EXPORTER_OTLP_ENDPOINT",
    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
    "OTEL_EXPORTER_OTLP_HEADERS",
    "OTEL_EXPORTER_OTLP_TRACES_HEADERS",
    "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT",
    "OTEL_EXPORTER_OTLP_METRICS_HEADERS",
    "OTEL_SERVICE_NAME",
    "OTEL_RESOURCE_ATTRIBUTES",
    "OTEL_EXPORTER_OTLP_COMPRESSION",
    "ZCODE_MODEL_TELEMETRY_ENABLED",
    "ZCODE_TELEMETRY_DEVICE_MID",
    // Historical identity variables are no longer supported but must still be removed from
    // every child env, so an old configuration cannot leak the raw account or a forgeable hash
    // to the host, Bash or MCP.
    "ZCODE_TELEMETRY_USER_ID",
    "ZCODE_TELEMETRY_USER_ID_HASH",
    "ZCODE_TELEMETRY_USER_SUBJECT_ID",
    "ZCODE_TELEMETRY_IDENTITY_STATE",
    "ZCODE_TELEMETRY_RUNTIME_SURFACE",
    "ZCODE_TELEMETRY_RUNTIME_DISTRIBUTION",
];

const NON_TOOL_PASSTHROUGH_RUNTIME_ENV_KEYS: [&str; 9] = [
    "NODE_ENV",
    "ELECTRON_RUN_AS_NODE",
    "NODE_NO_WARNINGS",
    // The CUA broker credentials must not come back to Bash or tool children through the tool
    // env passthrough (that would bypass the removal above).
    ZCODE_CUA_BROKER_SOCKET_ENV_KEY,
    "ZCODE_CUA_PERMISSION_BROKER_REFRESH_MARKER",
    "ZCODE_CUA_PLUGIN_AUTHORITY",
    ZCODE_REMOTE_RUNTIME_NETWORK_AUTHORITY_ENV_KEY,
    ZCODE_REMOTE_HTTP_PROXY_ENV_KEY,
    ZCODE_REMOTE_NO_PROXY_ENV_KEY,
];

fn sanitized_package_manager_env_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(
            r"^(npm_config|yarn|pnpm)_(http_proxy|https_proxy|proxy|all_proxy|no_proxy|cafile|ca)$",
            "i",
        )
        .expect("the package manager pattern is a valid expression")
    })
}

fn env_key_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(r"^[A-Za-z_][A-Za-z0-9_]*$", "")
            .expect("the env key pattern is a valid expression")
    })
}

/// The runtime environment named by `value` (any case, surrounding space ignored), or `None`.
pub fn normalize_zcode_runtime_env(value: Option<&str>) -> Option<ZCodeRuntimeEnv> {
    match value?
        .trim_matches(is_js_whitespace)
        .to_lowercase()
        .as_str()
    {
        "development" => Some(ZCodeRuntimeEnv::Development),
        "production" => Some(ZCodeRuntimeEnv::Production),
        "test" => Some(ZCodeRuntimeEnv::Test),
        _ => None,
    }
}

/// The runtime environment of `env`, or `fallback` (default production).
pub fn resolve_zcode_runtime_env(
    env: &EnvRecord,
    fallback: Option<ZCodeRuntimeEnv>,
) -> ZCodeRuntimeEnv {
    normalize_zcode_runtime_env(env.get(ZCODE_RUNTIME_ENV_KEY).map(String::as_str))
        .unwrap_or(fallback.unwrap_or(ZCodeRuntimeEnv::Production))
}

/// Exported so the services node module can inject the helper's plugin authority into the agent
/// spawn env (the agent-side plugin host verifies the broker authority through this variable).
pub const ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY: &str = "ZCODE_CUA_PLUGIN_AUTHORITY";

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapturedCuaBrokerCredentials {
    socket: String,
    plugin_authority: String,
    refresh_marker: Option<String>,
}

fn captured_cua_broker_credentials() -> &'static Mutex<Option<CapturedCuaBrokerCredentials>> {
    static CAPTURED: Mutex<Option<CapturedCuaBrokerCredentials>> = Mutex::new(None);
    &CAPTURED
}

fn trimmed_non_empty(env: &EnvRecord, key: &str) -> Option<String> {
    env.get(key)
        .map(|value| value.trim_matches(is_js_whitespace).to_owned())
        .filter(|value| !value.is_empty())
}

// The sanitising above removes the CUA broker socket from child envs (confused-deputy
// protection: no other MCP server, Bash or tool child may drive the authorised helper directly).
// But the CLI entry sanitises process.env during bootstrap before it resolves the `zcode-cua`
// server of the global ~/.polybius/cli/config.json, so the targeted injection could no longer
// read the credentials, and the global zcode-cua fell back to `--backend auto`, making
// Python/uvx the TCC subject (fail open, violating "Python/uvx must never become the implicit
// permission owner"). The credentials are therefore captured into private storage of this
// process before the removal, exposed only through getCapturedZCodeCuaBrokerCredentials() to the
// targeted injection path of bootstrap, and never written back into any child env.
fn capture_zcode_cua_broker_credentials(env: &EnvRecord) {
    let socket = trimmed_non_empty(env, ZCODE_CUA_BROKER_SOCKET_ENV_KEY);
    let plugin_authority = trimmed_non_empty(env, ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY);
    let refresh_marker = trimmed_non_empty(env, "ZCODE_CUA_PERMISSION_BROKER_REFRESH_MARKER");
    let mut captured = captured_cua_broker_credentials()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // The connection has no password: socket and authority (a config-provenance nonce) form a
    // valid credential set only when they appear together; half a set means the upstream
    // injection is incomplete or rotating.
    match (socket, plugin_authority) {
        (Some(socket), Some(plugin_authority)) => {
            *captured = Some(CapturedCuaBrokerCredentials {
                socket,
                plugin_authority,
                refresh_marker,
            });
        }
        (None, None) => {}
        // Half a credential set means the upstream injection is incomplete or rotating; drop the
        // old snapshot and fail closed, never reuse the other half.
        _ => *captured = None,
    }
}

/// The captured CUA broker credentials (both fields `None` when nothing valid was captured).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedZCodeCuaBrokerCredentials {
    /// The broker socket.
    pub socket: Option<String>,
    /// The plugin authority.
    pub plugin_authority: Option<String>,
    /// The refresh marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_marker: Option<String>,
}

/// A copy of the captured CUA broker credentials.
pub fn get_captured_zcode_cua_broker_credentials() -> CapturedZCodeCuaBrokerCredentials {
    let captured = captured_cua_broker_credentials()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match captured.as_ref() {
        Some(credentials) => CapturedZCodeCuaBrokerCredentials {
            socket: Some(credentials.socket.clone()),
            plugin_authority: Some(credentials.plugin_authority.clone()),
            refresh_marker: credentials.refresh_marker.clone(),
        },
        None => CapturedZCodeCuaBrokerCredentials::default(),
    }
}

/// Resets the captured state of this process; for tests only.
pub fn reset_captured_zcode_cua_broker_credentials_for_test() {
    *captured_cua_broker_credentials()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// A copy of `env` without the sanitised variables (the CUA broker credentials are captured
/// first).
pub fn sanitize_zcode_runtime_env(env: &EnvRecord) -> EnvRecord {
    capture_zcode_cua_broker_credentials(env);
    env.iter()
        .filter(|(key, _)| !should_sanitize_zcode_runtime_env_key(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// The passthrough variable that carries the sanitised proxy and certificate variables of
/// `env` (merged over those already passed through) to tools; empty when there are none.
pub fn build_zcode_tool_env_passthrough_env(env: &EnvRecord) -> EnvRecord {
    let mut captured = read_zcode_tool_env_passthrough_env(env);

    for (key, value) in env {
        if !should_capture_zcode_tool_env_passthrough_key(key) {
            continue;
        }
        captured.insert(key.clone(), value.clone());
    }

    stringify_zcode_tool_env_passthrough_env(&captured)
}

/// The variables carried by the passthrough variable of `env` (only valid names that may be
/// passed through, with string values).
pub fn read_zcode_tool_env_passthrough_env(env: &EnvRecord) -> EnvRecord {
    let Some(raw) = env
        .get(ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY)
        .filter(|raw| !raw.is_empty())
    else {
        return EnvRecord::new();
    };

    let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(raw) else {
        return EnvRecord::new();
    };
    parsed
        .iter()
        .filter_map(|(key, value)| {
            let value = value.as_str()?;
            (env_key_pattern().is_match(key) && should_capture_zcode_tool_env_passthrough_key(key))
                .then(|| (key.clone(), value.to_owned()))
        })
        .collect()
}

/// Removes the sanitised variables from `env` (the CUA broker credentials are captured first).
pub fn sanitize_zcode_runtime_env_in_place(env: &mut EnvRecord) {
    capture_zcode_cua_broker_credentials(env);
    env.retain(|key, _| !should_sanitize_zcode_runtime_env_key(key));
}

fn is_zcode_agent_telemetry_env_key(key: &str) -> bool {
    key.starts_with("OTEL_")
        || key.starts_with("ZCODE_TELEMETRY_")
        || key == "ZCODE_MODEL_TELEMETRY_ENABLED"
}

/// Whether the variable is removed from child process environments.
pub fn should_sanitize_zcode_runtime_env_key(key: &str) -> bool {
    let upper_key = key.to_uppercase();
    SANITIZED_RUNTIME_ENV_KEYS.contains(&upper_key.as_str())
        || sanitized_package_manager_env_pattern().is_match(key)
}

/// Whether the variable is passed through to tools.
pub fn should_capture_zcode_tool_env_passthrough_key(key: &str) -> bool {
    let upper_key = key.to_uppercase();
    if is_zcode_agent_telemetry_env_key(&upper_key) {
        return false;
    }
    if NON_TOOL_PASSTHROUGH_RUNTIME_ENV_KEYS.contains(&upper_key.as_str()) {
        return false;
    }
    should_sanitize_zcode_runtime_env_key(key)
}

fn stringify_zcode_tool_env_passthrough_env(captured: &EnvRecord) -> EnvRecord {
    let mut entries: Vec<(&String, &String)> = captured.iter().collect();
    entries.sort_by(|(left, _), (right, _)| locale_compare(left, right, CompareOptions::default()));
    if entries.is_empty() {
        return EnvRecord::new();
    }
    let object: Map<String, Value> = entries
        .into_iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect();
    EnvRecord::from([(
        ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY.to_owned(),
        zc_json::stringify::to_string(&Value::Object(object)),
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    const KEYS: [&str; 23] = [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "NODE_EXTRA_CA_CERTS",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "REQUESTS_CA_BUNDLE",
        "CURL_CA_BUNDLE",
        "GIT_SSL_CAINFO",
        "npm_config_proxy",
        "npm_config_ca",
        "NPM_CONFIG_CAFILE",
        "yarn_https_proxy",
        "pnpm_no_proxy",
        "http_proxy",
        "Http_Proxy",
        "a_b",
        "ab",
        "a1",
        "A_B",
        "aB",
        "Ab",
    ];

    /// A name comes in when its upper case form is a listed name, so besides letters, digits and `_`
    /// also U+017F, U+0131 and U+00DF, whose upper case forms are S, I and SS.
    #[test]
    fn names_of_variables_stand_in_the_order_of_node() {
        use crate::plugin_store_ordering::node_rows;
        assert!(should_capture_zcode_tool_env_passthrough_key(
            "\u{17f}sl_cert_f\u{131}le"
        ));
        let reach = |name: &str| {
            let letter = |c: char| c.is_ascii_alphabetic() || "_\u{17f}\u{131}\u{df}".contains(c);
            name.starts_with(letter) && name.chars().all(|c| letter(c) || c.is_ascii_digit())
        };
        let swaps = |left: &str, right: &str| {
            let out = stringify_zcode_tool_env_passthrough_env(&env(&[(left, ""), (right, "")]));
            let names: Map<String, Value> =
                serde_json::from_str(&out[ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY]).expect("JSON");
            names.keys().next().is_some_and(|first| first != left)
        };
        let asked = node_rows::judge(node_rows::DEFAULT, reach, |left, right| {
            node_rows::by_sort(swaps, left, right)
        });
        assert_eq!(asked, 45);
    }

    // Orders printed by the original under `./x js lanes/o1/pin2.ts`.
    #[test]
    fn locale_compare_matches_the_pinned_order() {
        let mut keys = KEYS.to_vec();
        keys.sort_by(|left, right| locale_compare(left, right, CompareOptions::default()));
        assert_eq!(
            keys,
            [
                "a_b",
                "A_B",
                "a1",
                "ab",
                "aB",
                "Ab",
                "ALL_PROXY",
                "CURL_CA_BUNDLE",
                "GIT_SSL_CAINFO",
                "http_proxy",
                "Http_Proxy",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "NO_PROXY",
                "NODE_EXTRA_CA_CERTS",
                "npm_config_ca",
                "NPM_CONFIG_CAFILE",
                "npm_config_proxy",
                "pnpm_no_proxy",
                "REQUESTS_CA_BUNDLE",
                "SSL_CERT_DIR",
                "SSL_CERT_FILE",
                "yarn_https_proxy",
            ]
        );
    }

    #[test]
    fn builds_the_passthrough_variable_like_the_original() {
        let mut record: EnvRecord = KEYS
            .iter()
            .map(|key| ((*key).to_owned(), format!("v-{key}")))
            .collect();
        record.insert("PATH".to_owned(), "/bin".to_owned());
        record.insert("OTEL_SERVICE_NAME".to_owned(), "x".to_owned());
        record.insert(ZCODE_CUA_BROKER_SOCKET_ENV_KEY.to_owned(), "s".to_owned());
        let built = build_zcode_tool_env_passthrough_env(&record);
        assert_eq!(
            built
                .get(ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY)
                .map(String::as_str),
            Some(
                r#"{"ALL_PROXY":"v-ALL_PROXY","CURL_CA_BUNDLE":"v-CURL_CA_BUNDLE","GIT_SSL_CAINFO":"v-GIT_SSL_CAINFO","http_proxy":"v-http_proxy","Http_Proxy":"v-Http_Proxy","HTTP_PROXY":"v-HTTP_PROXY","HTTPS_PROXY":"v-HTTPS_PROXY","NO_PROXY":"v-NO_PROXY","NODE_EXTRA_CA_CERTS":"v-NODE_EXTRA_CA_CERTS","npm_config_ca":"v-npm_config_ca","NPM_CONFIG_CAFILE":"v-NPM_CONFIG_CAFILE","npm_config_proxy":"v-npm_config_proxy","pnpm_no_proxy":"v-pnpm_no_proxy","REQUESTS_CA_BUNDLE":"v-REQUESTS_CA_BUNDLE","SSL_CERT_DIR":"v-SSL_CERT_DIR","SSL_CERT_FILE":"v-SSL_CERT_FILE","yarn_https_proxy":"v-yarn_https_proxy"}"#
            )
        );
        assert_eq!(built.len(), 1);
        assert!(build_zcode_tool_env_passthrough_env(&env(&[("PATH", "/bin")])).is_empty());
    }

    #[test]
    fn reads_only_valid_passthrough_entries() {
        let record = env(&[(
            ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY,
            r#"{"HTTP_PROXY":"p","9X":"y","PATH":"z","npm_config_ca":3,"no_proxy":"n"}"#,
        )]);
        assert_eq!(
            read_zcode_tool_env_passthrough_env(&record),
            env(&[("HTTP_PROXY", "p"), ("no_proxy", "n")])
        );
        let cases = ["", "[1]", "null", "{bad"];
        for raw in cases {
            assert!(
                read_zcode_tool_env_passthrough_env(&env(&[(
                    ZCODE_TOOL_ENV_PASSTHROUGH_ENV_KEY,
                    raw
                )]))
                .is_empty()
            );
        }
        let flags: Vec<bool> = ["a_b", "NODE_ENV", "OTEL_X", "npm_config_https_proxy"]
            .into_iter()
            .map(should_capture_zcode_tool_env_passthrough_key)
            .collect();
        assert_eq!(flags, [false, false, false, true]);
    }

    #[test]
    fn resolves_runtime_env_and_cua_switches() {
        assert_eq!(
            resolve_zcode_runtime_env(&env(&[(ZCODE_RUNTIME_ENV_KEY, " Test ")]), None),
            ZCodeRuntimeEnv::Test
        );
        assert_eq!(
            resolve_zcode_runtime_env(&env(&[]), Some(ZCodeRuntimeEnv::Development)),
            ZCodeRuntimeEnv::Development
        );
        assert_eq!(
            resolve_zcode_runtime_env(&env(&[(ZCODE_RUNTIME_ENV_KEY, "staging")]), None),
            ZCodeRuntimeEnv::Production
        );
        assert!(is_zcode_cua_internal_feature_enabled(&env(&[])));
        assert!(!is_zcode_cua_internal_feature_enabled(&env(&[(
            ZCODE_CUA_PRODUCT_HELPER_ENV_KEY,
            " OFF "
        )])));
        assert!(is_zcode_cua_internal_feature_enabled(&env(&[
            (ZCODE_CUA_PRODUCT_HELPER_ENV_KEY, "0"),
            (ZCODE_CUA_DEV_MODE_ENV_KEY, "on"),
        ])));
    }

    #[test]
    fn sanitizes_and_captures_broker_credentials() {
        reset_captured_zcode_cua_broker_credentials_for_test();
        let mut record = env(&[
            ("PATH", "/bin"),
            ("https_proxy", "p"),
            ("Yarn_CaFile", "c"),
            (ZCODE_CUA_BROKER_SOCKET_ENV_KEY, " /s.sock "),
            (ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY, "auth"),
        ]);
        assert_eq!(
            sanitize_zcode_runtime_env(&record),
            env(&[("PATH", "/bin")])
        );
        assert_eq!(
            get_captured_zcode_cua_broker_credentials(),
            CapturedZCodeCuaBrokerCredentials {
                socket: Some("/s.sock".to_owned()),
                plugin_authority: Some("auth".to_owned()),
                refresh_marker: None,
            }
        );
        sanitize_zcode_runtime_env_in_place(&mut record);
        assert_eq!(record, env(&[("PATH", "/bin")]));
        sanitize_zcode_runtime_env(&env(&[(ZCODE_CUA_BROKER_SOCKET_ENV_KEY, "/other")]));
        assert_eq!(
            get_captured_zcode_cua_broker_credentials(),
            CapturedZCodeCuaBrokerCredentials::default()
        );
    }
}
