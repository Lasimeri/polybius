//! `prepareTools` of `@ai-sdk/anthropic` 3.0.81 (`src/anthropic-prepare-tools.ts`), the
//! `CacheControlValidator` (`src/get-cache-control.ts`), the argument schemas of the provider
//! tools that `prepareTools` validates, and `createToolNameMapping` of `@ai-sdk/provider-utils`
//! 4.0.27 with the provider tool names of the messages model.
//!
//! Every provider tool id of the SDK maps to its wire object, in the SDK's key order and with
//! its betas. The tool factories themselves (`anthropic.tools.*`) are not ported: a provider tool
//! reaches this file as `Tool::Provider { id, args }` with the factory's arguments.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use zc_schema::schema::{Schema, array, boolean, literal, number, object, string, union};

use crate::error::AiError;
use crate::http::validate_types;
use crate::types::{ProviderOptions, Tool, ToolChoice, Warning};
use crate::util::JsObject;

/// The most cache breakpoints one request may set.
pub const MAX_CACHE_BREAKPOINTS: usize = 4;

/// `getCacheControl(providerMetadata)`: `anthropic.cacheControl`, else `anthropic.cache_control`.
pub fn get_cache_control(provider_options: Option<&ProviderOptions>) -> Option<Value> {
    let anthropic = provider_options?.get("anthropic")?;
    let value = anthropic
        .get("cacheControl")
        .filter(|v| !v.is_null())
        .or_else(|| anthropic.get("cache_control"))?;
    (!value.is_null()).then(|| value.clone())
}

/// JavaScript truthiness of a JSON value.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `CacheControlValidator`: counts breakpoints and collects the warnings of ignored ones.
#[derive(Debug, Default)]
pub struct CacheControlValidator {
    breakpoint_count: usize,
    warnings: Vec<Warning>,
}

impl CacheControlValidator {
    /// A validator without breakpoints.
    pub fn new() -> Self {
        Self::default()
    }

    /// `getCacheControl(providerMetadata, { type, canCache })`.
    pub fn get_cache_control(
        &mut self,
        provider_options: Option<&ProviderOptions>,
        context_type: &str,
        can_cache: bool,
    ) -> Option<Value> {
        let value = get_cache_control(provider_options).filter(truthy)?;
        if !can_cache {
            self.warnings.push(Warning::Unsupported {
                feature: "cache_control on non-cacheable context".into(),
                details: Some(format!(
                    "cache_control cannot be set on {context_type}. It will be ignored."
                )),
            });
            return None;
        }
        self.breakpoint_count += 1;
        if self.breakpoint_count > MAX_CACHE_BREAKPOINTS {
            self.warnings.push(Warning::Unsupported {
                feature: "cacheControl breakpoint limit".into(),
                details: Some(format!(
                    "Maximum {MAX_CACHE_BREAKPOINTS} cache breakpoints exceeded (found {}). This breakpoint will be ignored.",
                    self.breakpoint_count
                )),
            });
            return None;
        }
        Some(value)
    }

    /// `getWarnings()`.
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }
}

/// The provider tool names of the messages model (`providerToolNames` of `getArgs`).
pub const ANTHROPIC_PROVIDER_TOOL_NAMES: &[(&str, &str)] = &[
    ("anthropic.code_execution_20250522", "code_execution"),
    ("anthropic.code_execution_20250825", "code_execution"),
    ("anthropic.code_execution_20260120", "code_execution"),
    ("anthropic.computer_20241022", "computer"),
    ("anthropic.computer_20250124", "computer"),
    ("anthropic.text_editor_20241022", "str_replace_editor"),
    ("anthropic.text_editor_20250124", "str_replace_editor"),
    (
        "anthropic.text_editor_20250429",
        "str_replace_based_edit_tool",
    ),
    (
        "anthropic.text_editor_20250728",
        "str_replace_based_edit_tool",
    ),
    ("anthropic.bash_20241022", "bash"),
    ("anthropic.bash_20250124", "bash"),
    ("anthropic.memory_20250818", "memory"),
    ("anthropic.web_search_20250305", "web_search"),
    ("anthropic.web_search_20260209", "web_search"),
    ("anthropic.web_fetch_20250910", "web_fetch"),
    ("anthropic.web_fetch_20260209", "web_fetch"),
    (
        "anthropic.tool_search_regex_20251119",
        "tool_search_tool_regex",
    ),
    (
        "anthropic.tool_search_bm25_20251119",
        "tool_search_tool_bm25",
    ),
    ("anthropic.advisor_20260301", "advisor"),
];

/// `createToolNameMapping`: custom (tool set) names of provider tools and their wire names.
#[derive(Debug, Clone, Default)]
pub struct ToolNameMapping {
    custom_to_provider: Vec<(String, String)>,
    provider_to_custom: Vec<(String, String)>,
}

impl ToolNameMapping {
    /// The mapping of the provider tools in `tools`.
    pub fn new(tools: Option<&[Tool]>) -> Self {
        let mut mapping = ToolNameMapping::default();
        for tool in tools.unwrap_or(&[]) {
            let Tool::Provider { name, id, .. } = tool else {
                continue;
            };
            let Some((_, provider_name)) = ANTHROPIC_PROVIDER_TOOL_NAMES
                .iter()
                .find(|(tool_id, _)| tool_id == id)
            else {
                continue;
            };
            set_entry(&mut mapping.custom_to_provider, name, provider_name);
            set_entry(&mut mapping.provider_to_custom, provider_name, name);
        }
        mapping
    }

    /// `toProviderToolName(customToolName)`.
    pub fn to_provider_tool_name(&self, custom: &str) -> String {
        lookup(&self.custom_to_provider, custom)
    }

    /// `toCustomToolName(providerToolName)`.
    pub fn to_custom_tool_name(&self, provider: &str) -> String {
        lookup(&self.provider_to_custom, provider)
    }
}

fn set_entry(entries: &mut Vec<(String, String)>, key: &str, value: &str) {
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some((_, slot)) => *slot = value.to_string(),
        None => entries.push((key.to_string(), value.to_string())),
    }
}

fn lookup(entries: &[(String, String)], key: &str) -> String {
    entries
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| key.to_string())
}

fn user_location_schema() -> Schema {
    object([
        ("type", literal("approximate")),
        ("city", string().optional()),
        ("region", string().optional()),
        ("country", string().optional()),
        ("timezone", string().optional()),
    ])
    .optional()
}

/// The arguments of `webSearch_20250305` and `webSearch_20260209`.
pub fn web_search_args_schema() -> Schema {
    object([
        ("maxUses", number().optional()),
        ("allowedDomains", array(string()).optional()),
        ("blockedDomains", array(string()).optional()),
        ("userLocation", user_location_schema()),
    ])
}

/// The arguments of `webFetch_20250910` and `webFetch_20260209`.
pub fn web_fetch_args_schema() -> Schema {
    object([
        ("maxUses", number().optional()),
        ("allowedDomains", array(string()).optional()),
        ("blockedDomains", array(string()).optional()),
        ("citations", object([("enabled", boolean())]).optional()),
        ("maxContentTokens", number().optional()),
    ])
}

/// The arguments of `textEditor_20250728`.
pub fn text_editor_20250728_args_schema() -> Schema {
    object([("maxCharacters", number().optional())])
}

/// The arguments of `advisor_20260301`.
pub fn advisor_args_schema() -> Schema {
    object([
        ("model", string()),
        ("maxUses", number().optional()),
        (
            "caching",
            object([
                ("type", literal("ephemeral")),
                ("ttl", union(vec![literal("5m"), literal("1h")])),
            ])
            .optional(),
        ),
    ])
}

/// The result of [`prepare_tools`].
#[derive(Debug, Default)]
pub struct PreparedTools {
    /// The wire tools (`None` = `undefined`).
    pub tools: Option<Vec<Value>>,
    /// The wire tool choice (`None` = `undefined`).
    pub tool_choice: Option<Value>,
    /// Warnings.
    pub tool_warnings: Vec<Warning>,
    /// Betas the tools need, in insertion order.
    pub betas: Vec<String>,
}

/// The arguments of [`prepare_tools`].
pub struct PrepareToolsArgs<'a> {
    /// The tools.
    pub tools: Option<&'a [Tool]>,
    /// The tool choice.
    pub tool_choice: Option<&'a ToolChoice>,
    /// `disableParallelToolUse`.
    pub disable_parallel_tool_use: Option<bool>,
    /// The request's validator.
    pub validator: &'a mut CacheControlValidator,
    /// `supportsStructuredOutput`.
    pub supports_structured_output: Option<bool>,
    /// `supportsStrictTools`.
    pub supports_strict_tools: bool,
    /// `defaultEagerInputStreaming`.
    pub default_eager_input_streaming: bool,
}

fn add_beta(betas: &mut Vec<String>, beta: &str) {
    if !betas.iter().any(|b| b == beta) {
        betas.push(beta.to_string());
    }
}

fn arg(args: &Value, key: &str) -> Option<Value> {
    args.get(key).cloned()
}

fn provider_tool(
    id: &str,
    args: &Map<String, Value>,
    betas: &mut Vec<String>,
    warnings: &mut Vec<Warning>,
) -> Result<Option<Value>, AiError> {
    let raw = Value::Object(args.clone());
    let mut tool = JsObject::new();
    let put = |tool: &mut JsObject, key: &str, value: Option<Value>| tool.set(key, value);
    match id {
        "anthropic.code_execution_20250522" => {
            add_beta(betas, "code-execution-2025-05-22");
            put(&mut tool, "type", Some(json!("code_execution_20250522")));
            put(&mut tool, "name", Some(json!("code_execution")));
            put(&mut tool, "cache_control", None);
        }
        "anthropic.code_execution_20250825" => {
            add_beta(betas, "code-execution-2025-08-25");
            put(&mut tool, "type", Some(json!("code_execution_20250825")));
            put(&mut tool, "name", Some(json!("code_execution")));
        }
        "anthropic.code_execution_20260120" => {
            put(&mut tool, "type", Some(json!("code_execution_20260120")));
            put(&mut tool, "name", Some(json!("code_execution")));
        }
        "anthropic.computer_20250124"
        | "anthropic.computer_20251124"
        | "anthropic.computer_20241022" => {
            let (beta, kind) = match id {
                "anthropic.computer_20250124" => ("computer-use-2025-01-24", "computer_20250124"),
                "anthropic.computer_20251124" => ("computer-use-2025-11-24", "computer_20251124"),
                _ => ("computer-use-2024-10-22", "computer_20241022"),
            };
            add_beta(betas, beta);
            put(&mut tool, "name", Some(json!("computer")));
            put(&mut tool, "type", Some(json!(kind)));
            put(&mut tool, "display_width_px", arg(&raw, "displayWidthPx"));
            put(&mut tool, "display_height_px", arg(&raw, "displayHeightPx"));
            put(&mut tool, "display_number", arg(&raw, "displayNumber"));
            if kind == "computer_20251124" {
                put(&mut tool, "enable_zoom", arg(&raw, "enableZoom"));
            }
            put(&mut tool, "cache_control", None);
        }
        "anthropic.text_editor_20250124"
        | "anthropic.text_editor_20241022"
        | "anthropic.text_editor_20250429" => {
            let (beta, name, kind) = match id {
                "anthropic.text_editor_20250124" => (
                    "computer-use-2025-01-24",
                    "str_replace_editor",
                    "text_editor_20250124",
                ),
                "anthropic.text_editor_20241022" => (
                    "computer-use-2024-10-22",
                    "str_replace_editor",
                    "text_editor_20241022",
                ),
                _ => (
                    "computer-use-2025-01-24",
                    "str_replace_based_edit_tool",
                    "text_editor_20250429",
                ),
            };
            add_beta(betas, beta);
            put(&mut tool, "name", Some(json!(name)));
            put(&mut tool, "type", Some(json!(kind)));
            put(&mut tool, "cache_control", None);
        }
        "anthropic.text_editor_20250728" => {
            let args = validate_types(&raw, &text_editor_20250728_args_schema())?;
            put(
                &mut tool,
                "name",
                Some(json!("str_replace_based_edit_tool")),
            );
            put(&mut tool, "type", Some(json!("text_editor_20250728")));
            put(&mut tool, "max_characters", arg(&args, "maxCharacters"));
            put(&mut tool, "cache_control", None);
        }
        "anthropic.bash_20250124" | "anthropic.bash_20241022" => {
            let (beta, kind) = match id {
                "anthropic.bash_20250124" => ("computer-use-2025-01-24", "bash_20250124"),
                _ => ("computer-use-2024-10-22", "bash_20241022"),
            };
            add_beta(betas, beta);
            put(&mut tool, "name", Some(json!("bash")));
            put(&mut tool, "type", Some(json!(kind)));
            put(&mut tool, "cache_control", None);
        }
        "anthropic.memory_20250818" => {
            add_beta(betas, "context-management-2025-06-27");
            put(&mut tool, "name", Some(json!("memory")));
            put(&mut tool, "type", Some(json!("memory_20250818")));
        }
        "anthropic.web_fetch_20250910" | "anthropic.web_fetch_20260209" => {
            let (beta, kind) = match id {
                "anthropic.web_fetch_20250910" => ("web-fetch-2025-09-10", "web_fetch_20250910"),
                _ => ("code-execution-web-tools-2026-02-09", "web_fetch_20260209"),
            };
            add_beta(betas, beta);
            let args = validate_types(&raw, &web_fetch_args_schema())?;
            put(&mut tool, "type", Some(json!(kind)));
            put(&mut tool, "name", Some(json!("web_fetch")));
            put(&mut tool, "max_uses", arg(&args, "maxUses"));
            put(&mut tool, "allowed_domains", arg(&args, "allowedDomains"));
            put(&mut tool, "blocked_domains", arg(&args, "blockedDomains"));
            put(&mut tool, "citations", arg(&args, "citations"));
            put(
                &mut tool,
                "max_content_tokens",
                arg(&args, "maxContentTokens"),
            );
            put(&mut tool, "cache_control", None);
        }
        "anthropic.web_search_20250305" | "anthropic.web_search_20260209" => {
            let kind = if id == "anthropic.web_search_20260209" {
                add_beta(betas, "code-execution-web-tools-2026-02-09");
                "web_search_20260209"
            } else {
                "web_search_20250305"
            };
            let args = validate_types(&raw, &web_search_args_schema())?;
            put(&mut tool, "type", Some(json!(kind)));
            put(&mut tool, "name", Some(json!("web_search")));
            put(&mut tool, "max_uses", arg(&args, "maxUses"));
            put(&mut tool, "allowed_domains", arg(&args, "allowedDomains"));
            put(&mut tool, "blocked_domains", arg(&args, "blockedDomains"));
            put(&mut tool, "user_location", arg(&args, "userLocation"));
            put(&mut tool, "cache_control", None);
        }
        "anthropic.tool_search_regex_20251119" => {
            put(
                &mut tool,
                "type",
                Some(json!("tool_search_tool_regex_20251119")),
            );
            put(&mut tool, "name", Some(json!("tool_search_tool_regex")));
        }
        "anthropic.tool_search_bm25_20251119" => {
            put(
                &mut tool,
                "type",
                Some(json!("tool_search_tool_bm25_20251119")),
            );
            put(&mut tool, "name", Some(json!("tool_search_tool_bm25")));
        }
        "anthropic.advisor_20260301" => {
            add_beta(betas, "advisor-tool-2026-03-01");
            let args = validate_types(&raw, &advisor_args_schema())?;
            put(&mut tool, "type", Some(json!("advisor_20260301")));
            put(&mut tool, "name", Some(json!("advisor")));
            put(&mut tool, "model", arg(&args, "model"));
            put(&mut tool, "max_uses", arg(&args, "maxUses"));
            put(&mut tool, "caching", arg(&args, "caching"));
        }
        _ => {
            warnings.push(Warning::Unsupported {
                feature: format!("provider-defined tool {id}"),
                details: None,
            });
            return Ok(None);
        }
    }
    Ok(Some(tool.to_value()))
}

/// `prepareTools`: the wire tools, the tool choice, warnings and betas.
pub fn prepare_tools(args: PrepareToolsArgs<'_>) -> Result<PreparedTools, AiError> {
    let mut out = PreparedTools::default();
    let Some(tools) = args.tools.filter(|t| !t.is_empty()) else {
        return Ok(out);
    };
    let mut wire = Vec::new();
    for tool in tools {
        match tool {
            Tool::Function {
                name,
                description,
                input_schema,
                input_examples,
                provider_options,
                strict,
            } => {
                let cache_control = args.validator.get_cache_control(
                    provider_options.as_ref(),
                    "tool definition",
                    true,
                );
                let anthropic = provider_options.as_ref().and_then(|o| o.get("anthropic"));
                let option = |key: &str| {
                    anthropic
                        .and_then(|a| a.get(key))
                        .filter(|v| !v.is_null())
                        .cloned()
                };
                let eager = match option("eagerInputStreaming") {
                    Some(value) => truthy(&value),
                    None => args.default_eager_input_streaming,
                };
                let defer_loading = option("deferLoading");
                let allowed_callers = option("allowedCallers");
                if !args.supports_strict_tools
                    && let Some(strict) = strict
                {
                    out.tool_warnings.push(Warning::Unsupported {
                        feature: "strict".into(),
                        details: Some(format!(
                            "Tool '{name}' has strict: {strict}, but strict mode is not supported by this provider. The strict property will be ignored."
                        )),
                    });
                }
                let mut object = JsObject::new();
                object.set("name", Some(json!(name)));
                object.set("description", description.clone().map(Value::String));
                object.set("input_schema", Some(input_schema.clone()));
                object.set("cache_control", cache_control);
                if eager {
                    object.set("eager_input_streaming", Some(json!(true)));
                }
                if args.supports_strict_tools
                    && let Some(strict) = strict
                {
                    object.set("strict", Some(json!(strict)));
                }
                if let Some(defer) = defer_loading.clone() {
                    object.set("defer_loading", Some(defer));
                }
                if let Some(callers) = allowed_callers.clone() {
                    object.set("allowed_callers", Some(callers));
                }
                if let Some(examples) = input_examples {
                    let inputs = examples
                        .iter()
                        .map(|e| e.get("input").cloned().unwrap_or(Value::Null))
                        .collect();
                    object.set("input_examples", Some(Value::Array(inputs)));
                }
                wire.push(object.to_value());
                if args.supports_structured_output == Some(true) {
                    add_beta(&mut out.betas, "structured-outputs-2025-11-13");
                }
                if input_examples.is_some() || allowed_callers.is_some() {
                    add_beta(&mut out.betas, "advanced-tool-use-2025-11-20");
                }
            }
            Tool::Provider { id, args: a, .. } => {
                if let Some(value) = provider_tool(id, a, &mut out.betas, &mut out.tool_warnings)? {
                    wire.push(value);
                }
            }
        }
    }
    let disable = args.disable_parallel_tool_use;
    let with_disable = |kind: &str, name: Option<&str>| {
        let mut choice = JsObject::new();
        choice.set("type", Some(json!(kind)));
        if let Some(name) = name {
            choice.set("name", Some(json!(name)));
        }
        choice.set("disable_parallel_tool_use", disable.map(Value::Bool));
        choice.to_value()
    };
    match args.tool_choice {
        None => {
            out.tools = Some(wire);
            out.tool_choice = disable
                .filter(|d| *d)
                .map(|d| json!({ "type": "auto", "disable_parallel_tool_use": d }));
        }
        Some(ToolChoice::Auto) => {
            out.tools = Some(wire);
            out.tool_choice = Some(with_disable("auto", None));
        }
        Some(ToolChoice::Required) => {
            out.tools = Some(wire);
            out.tool_choice = Some(with_disable("any", None));
        }
        Some(ToolChoice::None) => {}
        Some(ToolChoice::Tool { tool_name }) => {
            out.tools = Some(wire);
            out.tool_choice = Some(with_disable("tool", Some(tool_name)));
        }
    }
    Ok(out)
}

/// The betas as an ordered set (`new Set([...])`).
pub fn merge_betas(lists: &[&[String]]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for list in lists {
        for beta in *list {
            if seen.insert(beta.clone()) {
                out.push(beta.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(value: Value) -> Option<ProviderOptions> {
        value.as_object().cloned()
    }

    #[test]
    fn breakpoints_beyond_four_are_ignored_with_a_warning() {
        let mut validator = CacheControlValidator::new();
        let marked = options(json!({"anthropic": {"cacheControl": {"type": "ephemeral"}}}));
        for _ in 0..4 {
            assert!(
                validator
                    .get_cache_control(marked.as_ref(), "x", true)
                    .is_some()
            );
        }
        assert!(
            validator
                .get_cache_control(marked.as_ref(), "x", true)
                .is_none()
        );
        assert!(
            validator
                .get_cache_control(marked.as_ref(), "thinking block", false)
                .is_none()
        );
        assert_eq!(validator.warnings().len(), 2);
        let snake = options(json!({"anthropic": {"cache_control": {"type": "ephemeral"}}}));
        assert_eq!(
            get_cache_control(snake.as_ref()),
            Some(json!({"type": "ephemeral"}))
        );
    }

    #[test]
    fn tool_names_map_both_ways() {
        let tools = vec![Tool::Provider {
            name: "search".into(),
            id: "anthropic.web_search_20260209".into(),
            args: Map::new(),
        }];
        let mapping = ToolNameMapping::new(Some(&tools));
        assert_eq!(mapping.to_provider_tool_name("search"), "web_search");
        assert_eq!(mapping.to_custom_tool_name("web_search"), "search");
        assert_eq!(
            mapping.to_custom_tool_name("code_execution"),
            "code_execution"
        );
    }
}
