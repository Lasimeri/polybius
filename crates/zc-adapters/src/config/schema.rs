//! Port of `apps/zcode-cli/packages/adapters/src/config/schema.ts`: the schema of the
//! configuration files (`~/.polybius/cli/config.json`, `zcode.json`, `.zcode/config.json`), the
//! legacy spellings it accepts and the diagnostics it produces.
//!
//! Differences from the TypeScript:
//! - A `RuntimeConfigPatch` produced here is the JavaScript object itself, a `serde_json::Value`
//!   (always an object), not the typed patch of `zc-contracts`: the merger of
//!   `config_merger.rs` works on objects with `Object.assign` and spread semantics, the key order
//!   of records is visible in what the configuration prints, and a number such as `1.5` (which
//!   the schema accepts for `network.timeout`) has no place in the contract's integer fields.
//!   `index.rs` converts to the typed `RuntimeConfig` at the end.
//! - `readPositiveNumber` is not ported: the TypeScript declares it and never calls it.
//! - The zod schemas are functions returning a `zc_schema::Schema` (PORTING 3), built once.
//!
//! Every message text and the key order of every parsed value were pinned by running the
//! original (`lanes/t4/config_probe.ts`, `lanes/t4/json_parse_probe.ts`).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_json::stringify::js_entries;
use zc_schema::{
    Schema, SchemaError, array, boolean, discriminated_union, enum_, literal, number, object,
    preprocess, record, string, union,
};

fn string_record_schema() -> Schema {
    record(string(), string())
}

fn positive_number_schema() -> Schema {
    number().finite().positive()
}

fn positive_integer_schema() -> Schema {
    number().int().positive()
}

fn model_stream_schema() -> Schema {
    object([("idleTimeoutMs", positive_number_schema().optional())])
}

fn permission_schema() -> Schema {
    object([
        (
            "mode",
            enum_(&["plan", "build", "edit", "yolo", "guarded", "auto"]).optional(),
        ),
        ("allowedTools", array(string()).optional()),
        ("disallowedTools", array(string()).optional()),
        ("autoApproveHighRisk", boolean().optional()),
        ("allowMediumRiskInAuto", boolean().optional()),
    ])
}

fn storage_schema() -> Schema {
    object([
        ("dir", string().min(1).optional()),
        ("sessionDbPath", string().min(1).optional()),
    ])
}

fn network_schema() -> Schema {
    object([
        ("httpProxy", string().min(1).optional()),
        ("noProxy", string().min(1).optional()),
        ("caCertFile", string().min(1).optional()),
        ("timeout", positive_number_schema().optional()),
    ])
}

fn features_schema() -> Schema {
    object([
        ("compact", boolean().optional()),
        ("rewind", boolean().optional()),
        ("subagent", boolean().optional()),
        ("memory", boolean().optional()),
        ("skill", boolean().optional()),
        ("mcp", boolean().optional()),
    ])
}

fn memory_schema() -> Schema {
    object([("use", boolean().optional())])
}

/// The fields every MCP server shape shares (the settings page and the MCP adapter support the
/// protocol choice; leaving it out here would drop the whole server under strict validation).
fn mcp_server_base_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("alwaysLoad", boolean().optional()),
        (
            "protocolVersion",
            enum_(&["auto", "legacy", "2026-07-28"]).optional(),
        ),
        ("enabled", boolean().optional()),
        ("timeoutMs", positive_number_schema().optional()),
    ]
}

fn mcp_oauth_schema() -> Schema {
    union(vec![
        object([
            ("type", literal("client_credentials")),
            ("clientId", string().min(1)),
            ("clientSecret", string().min(1)),
            ("clientName", string().min(1).optional()),
            ("scope", string().optional()),
        ])
        .strict(),
        object([
            ("type", literal("authorization_code")),
            ("clientId", string().min(1).optional()),
            ("clientSecret", string().min(1).optional()),
            ("clientName", string().min(1).optional()),
            ("redirectPath", string().min(1).optional()),
            ("scope", string().optional()),
        ])
        .strict(),
    ])
}

fn mcp_stdio_server_schema() -> Schema {
    let mut fields = mcp_server_base_fields();
    fields.extend([
        ("type", literal("stdio")),
        ("command", string().min(1)),
        ("args", array(string()).optional()),
        ("cwd", string().min(1).optional()),
        ("env", string_record_schema().optional()),
    ]);
    object(fields).strict()
}

fn mcp_remote_server_schema(type_: &str) -> Schema {
    let mut fields = mcp_server_base_fields();
    fields.extend([
        ("type", literal(type_)),
        ("url", string().min(1)),
        ("headers", string_record_schema().optional()),
        ("oauth", mcp_oauth_schema().optional()),
    ]);
    object(fields).strict()
}

/// `mcpServerSchema`: the legacy spellings are rewritten first, then one of the three shapes.
fn mcp_server_schema() -> Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA
        .get_or_init(|| {
            preprocess(
                normalize_mcp_server_config_input,
                discriminated_union(
                    "type",
                    vec![
                        mcp_stdio_server_schema(),
                        mcp_remote_server_schema("http"),
                        mcp_remote_server_schema("sse"),
                    ],
                ),
            )
        })
        .clone()
}

fn mcp_schema() -> Schema {
    object([("servers", record(string(), mcp_server_schema()).optional())])
}

fn plugin_option_value_schema() -> Schema {
    union(vec![string(), number(), boolean()])
}

fn plugin_marketplace_source_schema() -> Schema {
    let git_like = |source: &str, location: (&'static str, Schema)| {
        object([
            ("source", literal(source)),
            location,
            ("ref", string().min(1).optional()),
            ("path", string().min(1).optional()),
            ("sparsePaths", array(string().min(1)).optional()),
        ])
        .strict()
    };
    discriminated_union(
        "source",
        vec![
            object([
                ("source", literal("url")),
                ("url", string().min(1)),
                ("headers", string_record_schema().optional()),
            ])
            .strict(),
            git_like("github", ("repo", string().min(1))),
            git_like("git", ("url", string().min(1))),
            object([("source", literal("npm")), ("package", string().min(1))]).strict(),
            object([("source", literal("file")), ("path", string().min(1))]).strict(),
            object([("source", literal("directory")), ("path", string().min(1))]).strict(),
        ],
    )
}

fn plugins_schema() -> Schema {
    object([
        ("enabled", boolean().optional()),
        ("dirs", array(string().min(1)).optional()),
        ("enabledPlugins", record(string(), boolean()).optional()),
        (
            "extraKnownMarketplaces",
            record(
                string().min(1),
                object([("source", plugin_marketplace_source_schema())]).strict(),
            )
            .optional(),
        ),
        (
            "options",
            record(string(), record(string(), plugin_option_value_schema())).optional(),
        ),
        ("suppressedBuiltins", array(string().min(1)).optional()),
    ])
}

pub const LEGACY_CUA_PLUGIN_ID: &str = "zcode-cua@zcode-plugins-official";
pub const CANONICAL_CUA_PLUGIN_ID: &str = "computer-use@zcode-plugins-official";

/// The current id of a plugin: the legacy computer-use id becomes the canonical one.
pub fn canonicalize_plugin_id(plugin_id: &str) -> &str {
    if plugin_id == LEGACY_CUA_PLUGIN_ID {
        CANONICAL_CUA_PLUGIN_ID
    } else {
        plugin_id
    }
}

/// Every id a plugin may be stored under: the canonical computer-use id and its legacy id, or
/// the id itself.
pub fn plugin_id_aliases(plugin_id: &str) -> Vec<&str> {
    if canonicalize_plugin_id(plugin_id) == CANONICAL_CUA_PLUGIN_ID {
        vec![CANONICAL_CUA_PLUGIN_ID, LEGACY_CUA_PLUGIN_ID]
    } else {
        vec![plugin_id]
    }
}

fn skill_toggle_schema() -> Schema {
    object([("enable", boolean().optional())])
}

/// Skill / command availability override: the key is the absolute path of the `.md` file,
/// `enable: false` disables it.
fn skill_command_override_schema() -> Schema {
    object([("enable", boolean().optional())]).passthrough()
}

fn skill_command_overrides_schema() -> Schema {
    record(string(), skill_command_override_schema())
}

fn skills_schema() -> Schema {
    object([
        ("enabled", boolean().optional()),
        ("includeInstructions", boolean().optional()),
        ("metadataBudget", positive_number_schema().optional()),
        ("roots", array(string()).optional()),
    ])
    .catchall(skill_toggle_schema())
}

fn logging_schema() -> Schema {
    object([
        (
            "level",
            enum_(&["debug", "info", "warn", "error"]).optional(),
        ),
        ("format", enum_(&["text", "json"]).optional()),
    ])
}

fn ui_schema() -> Schema {
    object([
        (
            "locale",
            enum_(&["auto", "en-US", "zh-CN", "fa-IR"]).optional(),
        ),
        ("theme", enum_(&["auto", "dark", "light"]).optional()),
    ])
}

fn tool_concurrency_schema() -> Schema {
    object([("maxConcurrency", positive_number_schema().optional())])
}

fn model_anomaly_guard_schema() -> Schema {
    object([
        (
            "toolCallWarningThreshold",
            positive_integer_schema().optional(),
        ),
        (
            "repeatedToolCallWarningThreshold",
            positive_integer_schema().optional(),
        ),
        (
            "maxBudgetWarningsPerTurn",
            number().int().nonnegative().optional(),
        ),
    ])
}

// The hooks schema. Ideally a re-export of shared/workspace-hook-config, but in the original the
// two packages resolve physically different zod instances, so this copy is kept with the same
// validation semantics; the runtime validation of discovery and trust still uses the shared
// schema, this one only produces the load diagnostics of the configuration file.

/// `hookProcessSchema`.
pub fn hook_process_schema() -> Schema {
    object([
        ("type", literal("process")),
        ("command", string().min(1)),
        ("enabled", boolean().optional()),
        ("args", array(string()).optional()),
        ("timeoutMs", positive_number_schema().optional()),
        ("statusMessage", string().min(1).optional()),
    ])
    .passthrough()
}

/// `hookCommandSchema`.
pub fn hook_command_schema() -> Schema {
    object([
        ("type", literal("command")),
        ("command", string().min(1)),
        ("enabled", boolean().optional()),
        ("async", boolean().optional()),
        (
            "shell",
            union(vec![literal(true), string().min(1)]).optional(),
        ),
        ("timeout", positive_number_schema().optional()),
        ("timeoutMs", positive_number_schema().optional()),
        ("statusMessage", string().min(1).optional()),
    ])
    .passthrough()
}

/// `hookMatcherSchema`.
pub fn hook_matcher_schema() -> Schema {
    object([
        ("matcher", string().min(1).optional()),
        (
            "hooks",
            array(discriminated_union(
                "type",
                vec![hook_process_schema(), hook_command_schema()],
            ))
            .min(1),
        ),
    ])
    .strict()
}

/// `hooksSchema`.
pub fn hooks_schema() -> Schema {
    let events = [
        "SessionStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PermissionRequest",
        "PostToolUse",
        "PostToolUseFailure",
        "Stop",
    ]
    .map(|name| (name, array(hook_matcher_schema()).optional()));
    object([
        ("enabled", boolean().optional()),
        ("timeoutMs", positive_number_schema().optional()),
        ("maxOutputBytes", positive_number_schema().optional()),
        ("events", object(events).strict().optional()),
    ])
    .strict()
}

/// `ZCodeConfigFileSchema`: the whole file; unknown top-level keys (the legacy `provider` and
/// `model`, `theme`, anything) pass through and are ignored.
pub fn zcode_config_file_schema() -> Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA
        .get_or_init(|| {
            object([
                ("$schema", string().optional()),
                ("modelStream", model_stream_schema().optional()),
                ("permission", permission_schema().optional()),
                ("storage", storage_schema().optional()),
                ("network", network_schema().optional()),
                ("features", features_schema().optional()),
                ("memory", memory_schema().optional()),
                ("mcp", mcp_schema().optional()),
                ("plugins", plugins_schema().optional()),
                ("skills", skills_schema().optional()),
                ("skill", skill_command_overrides_schema().optional()),
                ("command", skill_command_overrides_schema().optional()),
                ("logging", logging_schema().optional()),
                ("ui", ui_schema().optional()),
                ("toolConcurrency", tool_concurrency_schema().optional()),
                ("modelAnomalyGuard", model_anomaly_guard_schema().optional()),
                ("hooks", hooks_schema().optional()),
            ])
            .passthrough()
        })
        .clone()
}

/// `ZCodeConfigFile`: a file after [`zcode_config_file_schema`] (a JSON object).
pub type ZCodeConfigFile = Value;

/// `"warning" | "error"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConfigDiagnosticSeverity {
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "error")]
    Error,
}

/// The kinds of configuration diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConfigDiagnosticCode {
    #[serde(rename = "config_file_invalid")]
    ConfigFileInvalid,
    #[serde(rename = "config_mcp_server_invalid")]
    ConfigMcpServerInvalid,
    #[serde(rename = "config_project_hooks_pending_trust")]
    ConfigProjectHooksPendingTrust,
}

impl ConfigDiagnosticCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ConfigDiagnosticCode::ConfigFileInvalid => "config_file_invalid",
            ConfigDiagnosticCode::ConfigMcpServerInvalid => "config_mcp_server_invalid",
            ConfigDiagnosticCode::ConfigProjectHooksPendingTrust => {
                "config_project_hooks_pending_trust"
            }
        }
    }
}

/// One problem found while loading a configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDiagnostic {
    pub code: ConfigDiagnosticCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub severity: ConfigDiagnosticSeverity,
}

/// The patch a file contributes and the diagnostics found on the way.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseConfigFileResult {
    /// The `RuntimeConfigPatch` (a JSON object).
    pub config: Value,
    pub diagnostics: Vec<ConfigDiagnostic>,
}

/// Rewrites the legacy spellings of one MCP server before the strict schema sees it.
fn normalize_mcp_server_config_input(value: &Value) -> Value {
    let Some(input) = value.as_object() else {
        return value.clone();
    };
    let mut server = input.clone();
    if !server.contains_key("env")
        && let Some(environment) = server.get("environment").cloned()
    {
        // Old configurations and some external imports use `environment`; the runtime only
        // reads `env`. Normalized at the entry so that one legacy server does not bring down
        // the whole file.
        server.insert("env".to_owned(), environment);
    }
    server.shift_remove("environment");

    let enable = server.get("enable").cloned();
    let enabled = server.get("enabled").cloned();
    if matches!(enable, Some(Value::Bool(_))) || matches!(enabled, Some(Value::Bool(_))) {
        // Legacy fallback: the desktop app once wrote the disabled state as `enable`, while the
        // contract field was always `enabled`. On a conflict "disabled" wins: reading only
        // `enabled` would bring back a server the user turned off.
        let next = if enable == Some(Value::Bool(false)) {
            Value::Bool(false)
        } else {
            match enabled {
                None | Some(Value::Null) => Value::Bool(true),
                Some(other) => other,
            }
        };
        server.insert("enabled".to_owned(), next);
    }
    server.shift_remove("enable");

    // External MCP configurations may carry provider-specific timeout fields. They are not
    // migrated, but the strict schema must still accept old imported entries.
    server.shift_remove("timeout");
    server.shift_remove("startup_timeout_sec");

    if server.get("type").and_then(Value::as_str) == Some("remote") {
        // External agent configurations often mark an HTTP server as remote.
        server.insert("type".to_owned(), Value::from("http"));
    } else if !matches!(server.get("type"), Some(Value::String(_))) {
        // The app treats the command shape as stdio by default; the command line infers the
        // same, so that an old app configuration without `type` does not block loading.
        if is_non_blank_string(server.get("command")) {
            server.insert("type".to_owned(), Value::from("stdio"));
        } else if is_non_blank_string(server.get("url")) {
            server.insert("type".to_owned(), Value::from("http"));
        }
    }

    let remote = matches!(
        server.get("type").and_then(Value::as_str),
        Some("http" | "sse")
    );
    if remote
        && !server.contains_key("headers")
        && let Some(headers) = server.get("http_headers").cloned()
    {
        // Old BigModel MCP configurations call the field `http_headers`.
        server.insert("headers".to_owned(), headers);
    }
    server.shift_remove("http_headers");

    Value::Object(server)
}

fn is_non_blank_string(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim_matches(is_js_whitespace).is_empty())
}

/// Parses a configuration file's JSON value into its patch. An invalid MCP server is dropped
/// with a warning; any other invalid value fails the whole file (the error's issues become the
/// `config_file_invalid` message in the file adapter).
pub fn parse_config_file_to_runtime_patch_with_diagnostics(
    value: &Value,
) -> Result<ParseConfigFileResult, SchemaError> {
    let mut diagnostics = Vec::new();
    let normalized = normalize_config_file_input(value, &mut diagnostics);
    let parsed = zcode_config_file_schema().parse(&normalized)?;
    Ok(ParseConfigFileResult {
        config: parsed_config_file_to_runtime_patch(&parsed),
        diagnostics,
    })
}

/// JavaScript truthiness of an optional value (absent, `null`, `false`, `0`, `""` are false).
pub(crate) fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn parsed_config_file_to_runtime_patch(parsed: &ZCodeConfigFile) -> Value {
    let mut config = Map::new();
    let get = |key: &str| parsed.get(key);
    let copy = |config: &mut Map<String, Value>, from: &str, to: &str| {
        if let Some(value) = get(from).filter(|value| is_truthy(Some(value))) {
            config.insert(to.to_owned(), value.clone());
        }
    };
    copy(&mut config, "modelStream", "modelStream");
    copy(&mut config, "permission", "permission");
    copy(&mut config, "storage", "storage");
    copy(&mut config, "network", "network");
    copy(&mut config, "features", "features");
    copy(&mut config, "memory", "memory");
    copy(&mut config, "mcp", "mcp");
    if let Some(plugins) = get("plugins").filter(|value| is_truthy(Some(value))) {
        config.insert("plugins".to_owned(), normalize_plugin_config(plugins));
    }
    if let Some(skills) = parse_skills_runtime_config(get("skills")) {
        config.insert("skills".to_owned(), Value::Object(skills));
    }
    let plural = parse_skill_overrides_from_plural_skills(get("skills"));
    let skill = get("skill").and_then(Value::as_object);
    if let Some(overrides) = merge_skill_command_overrides(&[skill, plural.as_ref()]) {
        config.insert("skillOverrides".to_owned(), Value::Object(overrides));
    }
    copy(&mut config, "command", "commandOverrides");
    copy(&mut config, "logging", "logging");
    copy(&mut config, "ui", "ui");
    copy(&mut config, "toolConcurrency", "toolConcurrency");
    copy(&mut config, "modelAnomalyGuard", "modelAnomalyGuard");
    copy(&mut config, "hooks", "hooks");
    Value::Object(config)
}

fn normalize_plugin_config(plugins: &Value) -> Value {
    let Some(input) = plugins.as_object() else {
        return Value::Object(Map::new());
    };
    let enabled_plugins = input
        .get("enabledPlugins")
        .and_then(Value::as_object)
        .map(|map| move_legacy_cua_entry(map.clone()));
    let suppressed_builtins = input
        .get("suppressedBuiltins")
        .and_then(Value::as_array)
        .map(|ids| {
            let mut out: Vec<Value> = Vec::new();
            for id in ids {
                let canonical = match id.as_str() {
                    Some(LEGACY_CUA_PLUGIN_ID) => Value::from(CANONICAL_CUA_PLUGIN_ID),
                    _ => id.clone(),
                };
                if canonical.as_str() == Some(CANONICAL_CUA_PLUGIN_ID)
                    && out
                        .iter()
                        .any(|v| v.as_str() == Some(CANONICAL_CUA_PLUGIN_ID))
                {
                    continue;
                }
                out.push(canonical);
            }
            out
        });
    let options = input
        .get("options")
        .and_then(Value::as_object)
        .map(|map| move_legacy_cua_entry(map.clone()));
    let mut next = input.clone();
    if let Some(enabled_plugins) = enabled_plugins {
        next.insert("enabledPlugins".to_owned(), Value::Object(enabled_plugins));
    }
    if let Some(suppressed_builtins) = suppressed_builtins {
        next.insert(
            "suppressedBuiltins".to_owned(),
            Value::Array(suppressed_builtins),
        );
    }
    if let Some(options) = options {
        next.insert("options".to_owned(), Value::Object(options));
    }
    Value::Object(next)
}

/// Moves the legacy computer-use entry of a map keyed by plugin id to the canonical id, unless
/// the canonical id has its own entry.
fn move_legacy_cua_entry(mut map: Map<String, Value>) -> Map<String, Value> {
    if let Some(legacy) = map.get(LEGACY_CUA_PLUGIN_ID).cloned() {
        if !map.contains_key(CANONICAL_CUA_PLUGIN_ID) {
            map.insert(CANONICAL_CUA_PLUGIN_ID.to_owned(), legacy);
        }
        map.shift_remove(LEGACY_CUA_PLUGIN_ID);
    }
    map
}

fn normalize_config_file_input(value: &Value, diagnostics: &mut Vec<ConfigDiagnostic>) -> Value {
    let Some(input) = value.as_object() else {
        return value.clone();
    };
    let mut root = input.clone();
    let Some(mcp) = root.get("mcp").and_then(Value::as_object).cloned() else {
        return Value::Object(root);
    };
    let Some(servers) = mcp.get("servers") else {
        return Value::Object(root);
    };

    let Some(servers) = servers.as_object() else {
        diagnostics.push(ConfigDiagnostic {
            code: ConfigDiagnosticCode::ConfigMcpServerInvalid,
            file_path: None,
            message: "mcp.servers must be a JSON object; ignoring all MCP servers.".to_owned(),
            path: Some("mcp.servers".to_owned()),
            severity: ConfigDiagnosticSeverity::Warning,
        });
        let mut next = mcp.clone();
        next.insert("servers".to_owned(), Value::Object(Map::new()));
        root.insert("mcp".to_owned(), Value::Object(next));
        return Value::Object(root);
    };

    let mut parsed_servers = Map::new();
    for (name, server) in js_entries(servers) {
        match mcp_server_schema().parse(server) {
            Ok(data) => {
                parsed_servers.insert(name.clone(), data);
            }
            Err(error) => {
                // An MCP server is optional tool configuration: one wrong server must not drop
                // the provider, plugin and other settings of the file.
                diagnostics.push(ConfigDiagnostic {
                    code: ConfigDiagnosticCode::ConfigMcpServerInvalid,
                    file_path: None,
                    message: format_issues(&error, "<server>"),
                    path: Some(format!("mcp.servers.{name}")),
                    severity: ConfigDiagnosticSeverity::Warning,
                });
            }
        }
    }
    let mut next = mcp.clone();
    next.insert("servers".to_owned(), Value::Object(parsed_servers));
    root.insert("mcp".to_owned(), Value::Object(next));
    Value::Object(root)
}

/// `formatMcpServerError` / `formatZodError`: each issue as `<dotted path>: <message>` (the
/// given placeholder for an empty path), joined by `; `.
pub(crate) fn format_issues(error: &SchemaError, root_placeholder: &str) -> String {
    error
        .issues
        .iter()
        .map(|issue| {
            let path = if issue.path.is_empty() {
                root_placeholder.to_owned()
            } else {
                issue
                    .path
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(".")
            };
            format!("{path}: {}", issue.message)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn parse_skills_runtime_config(skills: Option<&Value>) -> Option<Map<String, Value>> {
    let skills = skills?.as_object()?;
    let mut next = Map::new();
    for key in ["enabled", "includeInstructions", "metadataBudget", "roots"] {
        if let Some(value) = skills.get(key) {
            next.insert(key.to_owned(), value.clone());
        }
    }
    (!next.is_empty()).then_some(next)
}

fn parse_skill_overrides_from_plural_skills(skills: Option<&Value>) -> Option<Map<String, Value>> {
    let skills = skills?.as_object()?;
    let mut overrides = Map::new();
    for (path, value) in js_entries(skills) {
        if !is_absolute_config_path(path) || !is_skill_command_override_value(value) {
            continue;
        }
        // The settings page writes one skill switch as skills[<absolute SKILL.md path>]; the
        // agent runtime only reads skillOverrides, so the mapping happens here.
        let mut entry = Map::new();
        if let Some(enable) = value.get("enable") {
            entry.insert("enable".to_owned(), enable.clone());
        }
        overrides.insert(path.clone(), Value::Object(entry));
    }
    (!overrides.is_empty()).then_some(overrides)
}

fn merge_skill_command_overrides(
    overrides_list: &[Option<&Map<String, Value>>],
) -> Option<Map<String, Value>> {
    let mut merged = Map::new();
    for overrides in overrides_list.iter().flatten() {
        for (key, value) in js_entries(overrides) {
            merged.insert(key.clone(), value.clone());
        }
    }
    (!merged.is_empty()).then_some(merged)
}

fn is_skill_command_override_value(value: &Value) -> bool {
    match value.as_object() {
        Some(map) => map.get("enable").is_none_or(Value::is_boolean),
        None => false,
    }
}

fn is_absolute_config_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || path.starts_with('\\')
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/'))
}
