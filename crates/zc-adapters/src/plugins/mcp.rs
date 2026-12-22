//! Port of `apps/zcode-cli/packages/adapters/src/plugins/mcp.ts`: the MCP servers a plugin
//! declares in `.mcp.json` and in its manifest, with their `${...}` variables resolved.
//!
//! Differences: the key of a `user_config` variable is looked up among the values that are there;
//! the original's plain objects also find the members every JavaScript object inherits
//! (`${user_config.toString}` becomes the text of a function there, "Missing plugin user_config
//! value" here). `readExternalEnvVar` is imported and not used by the original.

use serde_json::{Map, Value};
use zc_contracts::interfaces::mcp_port::{
    McpHttpServerConfig, McpOAuthConfig, McpServerConfig, McpServerConfigBase,
    McpServerRuntimeSource, McpServerRuntimeSourceKind, McpSseServerConfig, McpStdioServerConfig,
};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::plugins::index::{
    PluginDiagnostic, PluginDiagnosticCode, PluginDiagnosticSeverity, PluginManifest,
    PluginOptionValue, PluginOptionValues, ZCODE_OFFICIAL_PLUGIN_MARKETPLACE,
};
use zc_json::stringify::js_ordered;
use zc_shared::mcp::ZCODE_PLUGIN_ID_ENV_KEY;
use zc_shared::official_mcp_auth::find_official_mcp_reserved_headers;

use super::helpers::{is_not_found_error, js_string_of, read_text, resolve_inside};
use super::hook_sources::diagnostic;
use super::mcp_official_auth::{build_official_provenance, parse_zcode_official_auth};
use super::source_errors::PluginError;
use super::types::LoadedPlugin;
use crate::config::file_config_adapter::js_json_parse;
use crate::skills::roots::join;

/// The environment the variables are read from.
pub type PluginEnv = JsRecord<Option<String>>;

/// The declared servers as they are written: those of `.mcp.json`, overridden by the manifest's.
pub fn load_plugin_mcp_server_definitions(
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Map<String, Value> {
    let path = join(&loaded.root_path, ".mcp.json");
    let mut merged = load_mcp_servers_from_file(&path, loaded, diagnostics);
    if let Some(spec) = &loaded.manifest.mcp_servers {
        merged.extend(load_mcp_servers_from_spec(spec, loaded, diagnostics));
    }
    js_ordered(merged)
}

/// What [`resolve_plugin_mcp_servers`] resolves with.
pub struct ResolvePluginMcpServersInput<'a> {
    /// The plugin's data directory.
    pub data_path: &'a str,
    /// The definitions when the caller has read them already.
    pub definitions: Option<&'a Map<String, Value>>,
    /// The environment.
    pub env: &'a PluginEnv,
    /// The plugin.
    pub loaded: &'a LoadedPlugin,
    /// The user's options of the plugin.
    pub options: &'a PluginOptionValues,
    /// The working directory.
    pub working_directory: &'a str,
}

/// The servers of a plugin, ready to start, by their name `plugin:<name>:<server>`. A server that
/// cannot be resolved is left out with a diagnostic.
pub fn resolve_plugin_mcp_servers(
    input: &ResolvePluginMcpServersInput<'_>,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> JsRecord<McpServerConfig> {
    let read;
    let merged = match input.definitions {
        Some(definitions) => definitions,
        None => {
            read = load_plugin_mcp_server_definitions(input.loaded, diagnostics);
            &read
        }
    };
    let context = VariableContext {
        data_path: input.data_path,
        env: input.env,
        loaded: input.loaded,
        options: input.options,
        user_config_defaults: get_user_config_defaults(&input.loaded.manifest),
        working_directory: input.working_directory,
    };
    let mut result = JsRecord::new();
    for (name, server) in merged {
        match resolve_mcp_server_config(server, &context, name) {
            Ok(config) => {
                result.insert(to_namespaced_server_name(input.loaded, name), config);
            }
            Err(error) => diagnostics.push(diagnostic(
                input.loaded,
                if error.variable {
                    PluginDiagnosticCode::PluginVariableMissing
                } else {
                    PluginDiagnosticCode::PluginMcpServerDisabled
                },
                error.message,
                &input.loaded.manifest_path,
                PluginDiagnosticSeverity::Error,
            )),
        }
    }
    result
}

fn to_namespaced_server_name(loaded: &LoadedPlugin, server_name: &str) -> String {
    format!("plugin:{}:{server_name}", loaded.manifest.name)
}

fn load_mcp_servers_from_spec(
    spec: &Value,
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Map<String, Value> {
    match spec {
        Value::String(raw_path) => match resolve_inside(&loaded.root_path, raw_path) {
            Some(path) => load_mcp_servers_from_file(&path, loaded, diagnostics),
            None => {
                diagnostics.push(diagnostic(
                    loaded,
                    PluginDiagnosticCode::PluginComponentPathInvalid,
                    format!("Plugin mcpServers path escapes plugin root: {raw_path}"),
                    &loaded.manifest_path,
                    PluginDiagnosticSeverity::Error,
                ));
                Map::new()
            }
        },
        Value::Array(items) => {
            let mut merged = Map::new();
            for item in items {
                merged.extend(load_mcp_servers_from_spec(item, loaded, diagnostics));
            }
            js_ordered(merged)
        }
        value => normalize_mcp_servers_shape(value, loaded, diagnostics),
    }
}

fn load_mcp_servers_from_file(
    path: &str,
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Map<String, Value> {
    let message = match read_text(path) {
        Ok(text) => match js_json_parse(&text) {
            Ok(value) => return normalize_mcp_servers_shape(&value, loaded, diagnostics),
            Err(message) => message,
        },
        Err(error) if is_not_found_error(&error) => return Map::new(),
        Err(error) => error.message,
    };
    diagnostics.push(diagnostic(
        loaded,
        PluginDiagnosticCode::PluginMcpReadFailed,
        message,
        path,
        PluginDiagnosticSeverity::Error,
    ));
    Map::new()
}

fn normalize_mcp_servers_shape(
    value: &Value,
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Map<String, Value> {
    let Value::Object(value) = value else {
        diagnostics.push(diagnostic(
            loaded,
            PluginDiagnosticCode::PluginMcpInvalid,
            "Plugin MCP config must be an object".to_string(),
            &loaded.manifest_path,
            PluginDiagnosticSeverity::Error,
        ));
        return Map::new();
    };
    let servers = match value.get("mcpServers") {
        Some(Value::Object(servers)) => servers,
        _ => value,
    };
    servers
        .iter()
        .filter(|(_, config)| config.is_object())
        .map(|(name, config)| (name.clone(), config.clone()))
        .collect()
}

struct VariableContext<'a> {
    data_path: &'a str,
    env: &'a PluginEnv,
    loaded: &'a LoadedPlugin,
    options: &'a PluginOptionValues,
    user_config_defaults: PluginOptionValues,
    working_directory: &'a str,
}

/// `Error`, or `PluginVariableError` when `variable` is set.
struct ResolveError {
    message: String,
    variable: bool,
}

impl ResolveError {
    fn plain(message: impl Into<String>) -> ResolveError {
        ResolveError {
            message: message.into(),
            variable: false,
        }
    }

    fn variable(message: impl Into<String>) -> ResolveError {
        ResolveError {
            message: message.into(),
            variable: true,
        }
    }
}

impl From<PluginError> for ResolveError {
    fn from(error: PluginError) -> ResolveError {
        ResolveError::plain(error.message)
    }
}

fn get_user_config_defaults(manifest: &PluginManifest) -> PluginOptionValues {
    manifest
        .user_config
        .iter()
        .flat_map(|options| options.iter())
        .filter_map(|(key, option)| Some((key.clone(), option.default.clone()?)))
        .collect()
}

/// Whether a field may show a secret: only the environment, the headers and the client secret.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sensitive {
    Allowed,
    Refused,
}

fn resolve_mcp_server_config(
    server: &Value,
    context: &VariableContext<'_>,
    mcp_key: &str,
) -> Result<McpServerConfig, ResolveError> {
    let Value::Object(server) = server else {
        return Err(ResolveError::plain("MCP server config must be an object"));
    };
    let type_ = match server.get("type") {
        Some(Value::String(type_)) => type_.as_str(),
        _ => infer_mcp_type(server),
    };
    if !["stdio", "http", "sse"].contains(&type_) {
        return Err(ResolveError::plain(format!(
            "Unsupported MCP transport: {type_}"
        )));
    }
    // The members every transport has are read here and nowhere else: each transport once built
    // its own configuration and lost `alwaysLoad`. The source goes by the marketplace, which also
    // covers an official plugin whose source is `cache`.
    let flag = |key: &str| server.get(key).and_then(Value::as_bool);
    let base = McpServerConfigBase {
        always_load: flag("alwaysLoad"),
        enabled: flag("enabled"),
        isolation: None,
        protocol_version: None,
        source: Some(McpServerRuntimeSource {
            kind: if context.loaded.marketplace == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE {
                McpServerRuntimeSourceKind::Builtin
            } else {
                McpServerRuntimeSourceKind::Plugin
            },
        }),
        timeout_ms: server.get("timeoutMs").and_then(integer),
    };

    // zcode_official is for http and stdio. With sse the server is disabled, not silently run
    // without it. A stdio server sends its requests itself; the identity goes with every protocol
    // message in `_meta`; sse has no such channel.
    let official_auth = parse_zcode_official_auth(server.get("auth"), mcp_key)?;
    if official_auth.is_some() && type_ == "sse" {
        return Err(ResolveError::plain(format!(
            "MCP server {mcp_key}: zcode_official auth requires type \"http\" or \"stdio\", got \
             \"{type_}\""
        )));
    }
    let both_auths = || {
        ResolveError::plain(format!(
            "MCP server {mcp_key}: zcode_official auth cannot be combined with oauth"
        ))
    };
    // The provenance is the host's; an `official` member of the file is never read.
    let official = official_auth
        .is_some()
        .then(|| build_official_provenance(mcp_key, &context.loaded.id));

    if type_ == "stdio" {
        let command = require_string(server.get("command"), "stdio MCP server requires command")?;
        // stdio has no OAuth; declaring both is refused like for http.
        if official_auth.is_some() && server.contains_key("oauth") {
            return Err(both_auths());
        }
        let mut declared = Map::new();
        for (name, value) in [
            ("CLAUDE_PROJECT_DIR", context.working_directory),
            ("ZCODE_PLUGIN_DATA", context.data_path),
            ("ZCODE_PLUGIN_ROOT", &context.loaded.root_path),
            ("ZCODE_PROJECT_DIR", context.working_directory),
            ("CLAUDE_PLUGIN_DATA", context.data_path),
            ("CLAUDE_PLUGIN_ROOT", &context.loaded.root_path),
        ] {
            declared.insert(name.to_string(), Value::from(value));
        }
        if let Some(Value::Object(env)) = server.get("env") {
            declared.extend(env.clone());
        }
        let mut env = resolve_string_record(&js_ordered(declared), context, Sensitive::Allowed)?;
        // Written last: a manifest may set its own environment, but the plugin's identity comes
        // from the local registry, so no third party can pass for a built-in plugin and get the
        // broker credentials meant for it.
        env.insert(
            ZCODE_PLUGIN_ID_ENV_KEY.to_string(),
            Value::from(context.loaded.id.as_str()),
        );
        let command = resolve_template(command, context, Sensitive::Refused)?;
        let args = match server.get("args") {
            Some(Value::Array(args)) => Some(
                args.iter()
                    .filter_map(Value::as_str)
                    .map(|arg| resolve_template(arg, context, Sensitive::Refused))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            _ => None,
        };
        let cwd = resolve_optional(server.get("cwd"), context, Sensitive::Refused)?;
        return Ok(McpServerConfig::Stdio(McpStdioServerConfig {
            base,
            command,
            args,
            cwd,
            env: Some(env),
            auth: official_auth,
            official,
        }));
    }

    let url = require_string(
        server.get("url"),
        &format!("{type_} MCP server requires url"),
    )?;
    let headers = match server.get("headers") {
        Some(Value::Object(headers)) => {
            Some(resolve_string_record(headers, context, Sensitive::Allowed)?)
        }
        _ => None,
    };
    let oauth = resolve_mcp_oauth_config(server.get("oauth"), context)?;
    if official_auth.is_some() {
        if oauth.is_some() {
            return Err(both_auths());
        }
        // Reserved headers are refused for the official authentication only: another server may
        // well carry a static authorization header.
        let pairs: Option<Vec<(String, String)>> = headers.as_ref().map(|headers| {
            headers
                .iter()
                .map(|(name, value)| (name.clone(), value.as_str().unwrap_or("").to_string()))
                .collect()
        });
        let reserved = find_official_mcp_reserved_headers(pairs.as_deref());
        if !reserved.is_empty() {
            return Err(ResolveError::plain(format!(
                "MCP server {mcp_key}: static headers must not contain reserved header(s): {}",
                reserved.join(", ")
            )));
        }
    }
    let url = resolve_template(url, context, Sensitive::Refused)?;
    if type_ == "sse" {
        return Ok(McpServerConfig::Sse(McpSseServerConfig {
            base,
            url,
            headers,
            oauth,
        }));
    }
    Ok(McpServerConfig::Http(McpHttpServerConfig {
        base,
        url,
        headers,
        oauth,
        auth: official_auth,
        official,
    }))
}

/// A number as whole milliseconds.
fn integer(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        let number = value.as_f64()?;
        #[allow(clippy::cast_possible_truncation)] // the cast saturates
        Some(number as i64)
    })
}

fn resolve_mcp_oauth_config(
    value: Option<&Value>,
    context: &VariableContext<'_>,
) -> Result<Option<McpOAuthConfig>, ResolveError> {
    let Some(Value::Object(value)) = value else {
        return Ok(None);
    };
    let required = |key: &str, sensitive| {
        let message = format!("MCP OAuth client_credentials requires {key}");
        resolve_template(
            require_string(value.get(key), &message)?,
            context,
            sensitive,
        )
    };
    let optional = |key: &str, sensitive| resolve_optional(value.get(key), context, sensitive);
    match value.get("type").and_then(Value::as_str) {
        Some("client_credentials") => Ok(Some(McpOAuthConfig::ClientCredentials {
            client_id: required("clientId", Sensitive::Refused)?,
            client_secret: required("clientSecret", Sensitive::Allowed)?,
            client_name: optional("clientName", Sensitive::Refused)?,
            scope: optional("scope", Sensitive::Refused)?,
        })),
        Some("authorization_code") => Ok(Some(McpOAuthConfig::AuthorizationCode {
            client_id: optional("clientId", Sensitive::Refused)?,
            client_secret: optional("clientSecret", Sensitive::Allowed)?,
            client_name: optional("clientName", Sensitive::Refused)?,
            redirect_path: optional("redirectPath", Sensitive::Refused)?,
            scope: optional("scope", Sensitive::Refused)?,
        })),
        _ => Err(ResolveError::plain(format!(
            "Unsupported MCP OAuth type: {}",
            js_string_of(value.get("type"))
        ))),
    }
}

fn infer_mcp_type(server: &Map<String, Value>) -> &'static str {
    match server.get("command") {
        Some(Value::String(_)) => "stdio",
        _ => "http",
    }
}

fn require_string<'a>(value: Option<&'a Value>, message: &str) -> Result<&'a str, ResolveError> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| ResolveError::plain(message))
}

fn resolve_optional(
    value: Option<&Value>,
    context: &VariableContext<'_>,
    sensitive: Sensitive,
) -> Result<Option<String>, ResolveError> {
    value
        .and_then(Value::as_str)
        .map(|text| resolve_template(text, context, sensitive))
        .transpose()
}

fn resolve_string_record(
    record: &Map<String, Value>,
    context: &VariableContext<'_>,
    sensitive: Sensitive,
) -> Result<Map<String, Value>, ResolveError> {
    let mut result = Map::new();
    for (key, value) in record {
        if let Value::String(text) = value {
            let resolved = resolve_template(text, context, sensitive)?;
            result.insert(key.clone(), Value::from(resolved));
        }
    }
    Ok(result)
}

/// Replaces every `${name}` (`/\$\{([^}]+)\}/g`).
fn resolve_template(
    value: &str,
    context: &VariableContext<'_>,
    sensitive: Sensitive,
) -> Result<String, ResolveError> {
    let mut result = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let body = &rest[start + 2..];
        match body.find('}') {
            // `${}` is no variable; the text behind it may hold one.
            Some(0) => {
                result.push_str(&rest[..start + 2]);
                rest = body;
            }
            Some(end) => {
                result.push_str(&rest[..start]);
                let name = &body[..end];
                match resolve_variable(name, context, sensitive)? {
                    Some(replacement) => result.push_str(&replacement),
                    None => result.push_str(&rest[start..start + 2 + end + 1]),
                }
                rest = &body[end + 1..];
            }
            None => break,
        }
    }
    result.push_str(rest);
    Ok(result)
}

/// The value of a variable; `None` leaves the text as it is.
fn resolve_variable(
    name: &str,
    context: &VariableContext<'_>,
    sensitive: Sensitive,
) -> Result<Option<String>, ResolveError> {
    match name {
        "CLAUDE_PLUGIN_ROOT" | "ZCODE_PLUGIN_ROOT" => {
            return Ok(Some(context.loaded.root_path.clone()));
        }
        "CLAUDE_PLUGIN_DATA" | "ZCODE_PLUGIN_DATA" => {
            return Ok(Some(context.data_path.to_string()));
        }
        "CLAUDE_PROJECT_DIR" | "ZCODE_PROJECT_DIR" => {
            return Ok(Some(context.working_directory.to_string()));
        }
        "CLAUDE_CODE_SESSION_ID" | "CLAUDE_SESSION_ID" | "ZCODE_SESSION_ID" => {
            return Err(ResolveError::variable(format!(
                "Plugin variable requires a runtime session context: {name}"
            )));
        }
        "CLAUDE_SKILL_DIR" | "ZCODE_SKILL_DIR" => {
            return Err(ResolveError::variable(format!(
                "Plugin variable requires a skill context: {name}"
            )));
        }
        _ => {}
    }
    if let Some(key) = name.strip_prefix("user_config.") {
        let is_sensitive = context
            .loaded
            .manifest
            .user_config
            .as_ref()
            .and_then(|options| options.get(key))
            .is_some_and(|option| option.sensitive == Some(true));
        if is_sensitive && sensitive == Sensitive::Refused {
            return Err(ResolveError::variable(format!(
                "Sensitive plugin user_config value cannot be used in this field: {key}"
            )));
        }
        let value = context
            .options
            .get(key)
            .or_else(|| context.user_config_defaults.get(key))
            .ok_or_else(|| {
                ResolveError::variable(format!("Missing plugin user_config value: {key}"))
            })?;
        return Ok(Some(match value {
            PluginOptionValue::String(text) => text.clone(),
            PluginOptionValue::Number(number) => {
                zc_json::stringify::to_string(&Value::Number(number.clone()))
            }
            PluginOptionValue::Boolean(flag) => flag.to_string(),
        }));
    }
    // Another name is an environment variable only where a secret may stand, so that no token is
    // spread into arguments, addresses or other visible fields.
    if name.starts_with("ZCODE_")
        || (sensitive == Sensitive::Allowed && is_environment_variable_name(name))
    {
        return match context.env.get(name).cloned().flatten() {
            Some(value) => Ok(Some(value)),
            None => Err(ResolveError::variable(format!(
                "Missing environment variable: {name}"
            ))),
        };
    }
    Ok(None)
}

/// `/^[A-Za-z_][A-Za-z0-9_]*$/`.
fn is_environment_variable_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::{parts, parts_variables};

    #[test]
    fn servers_are_read_and_resolved_as_the_original_does_it() {
        let mut resolved = 0;
        for case in parts("mcp") {
            let mut diagnostics = Vec::new();
            let definitions = load_plugin_mcp_server_definitions(&case.loaded, &mut diagnostics);
            case.assert("definitions", &json!([definitions, diagnostics]));
            let mut results = Vec::new();
            for variables in parts_variables() {
                let options =
                    serde_json::from_value(variables["options"].clone()).expect("options");
                let env = serde_json::from_value(variables["env"].clone()).expect("an environment");
                let mut diagnostics = Vec::new();
                let servers = resolve_plugin_mcp_servers(
                    &ResolvePluginMcpServersInput {
                        data_path: &case.scratch("data"),
                        definitions: None,
                        env: &env,
                        loaded: &case.loaded,
                        options: &options,
                        working_directory: &case.scratch("work"),
                    },
                    &mut diagnostics,
                );
                resolved += servers.len();
                results.push(json!([servers, diagnostics]));
            }
            case.assert("servers", &json!(results));
        }
        assert!(resolved > 40, "{resolved}");
    }
}
