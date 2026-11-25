//! Port of `apps/zcode-cli/packages/contracts/src/tools/websearch.ts`: the provider-visible
//! WebSearch wrapper and the internal provider-native schema definitions.
//!
//! The `*JsonSchema`, `WEBSEARCH_PROVIDER_NATIVE_SPEC` and `WEBSEARCH_TOOL_CONTRACT` constants
//! are functions (they hold heap data). Fractional numbers of the output (`durationMs`, the
//! model usage counters, typed `z.number()`) are `f64` written the way JavaScript writes
//! numbers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{PathSegment, RefineParams, Schema, array, number, object, string};

use super::contract::{
    ProviderNativeToolFallback, ProviderNativeToolKind, ProviderNativeToolSpec,
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolExecutionMode, ToolPermissionPatternSource,
    ToolPermissionSpec, ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use super::json_schema::to_tool_json_schema;
use crate::interfaces::session_port::RiskLevel;
use crate::model::index::JsonSchema;

const DEFAULT_MAX_USES: i64 = 8;
const MAX_USES: i64 = 8;

fn web_search_provider_input_schema() -> Schema {
    object([
        ("query", string().min(2).describe("The search query to use")),
        (
            "allowed_domains",
            array(string())
                .optional()
                .describe("Only include search results from these domains"),
        ),
        (
            "blocked_domains",
            array(string())
                .optional()
                .describe("Never include search results from these domains"),
        ),
    ])
    .strict()
}

/// The input of the WebSearch tool: the provider input plus `maxUses`; allowed and blocked
/// domains exclude each other.
pub fn web_search_input_schema() -> Schema {
    web_search_provider_input_schema()
        .extend([(
            "maxUses",
            number()
                .int()
                .min(1)
                .max(MAX_USES)
                .optional()
                .describe(&format!(
                    "Maximum provider-native searches in the internal web_search request, default {DEFAULT_MAX_USES}"
                )),
        )])
        .strict()
        .refine(
            |input| {
                let non_empty = |key: &str| {
                    input
                        .get(key)
                        .and_then(Value::as_array)
                        .is_some_and(|domains| !domains.is_empty())
                };
                !(non_empty("allowed_domains") && non_empty("blocked_domains"))
            },
            RefineParams::new()
                .message("allowed_domains and blocked_domains cannot both be specified")
                .path(vec![PathSegment::Key("blocked_domains".to_string())]),
        )
}

/// The type inferred from [`web_search_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchInput {
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_domains: Option<Vec<String>>,
    #[serde(rename = "maxUses", default, skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<i64>,
}

/// `WebSearchInputJsonSchema`: the model sees the provider input only.
pub fn web_search_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&web_search_provider_input_schema())
}

/// The arguments of the provider-native `web_search` tool (any other key is kept in `extra`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchProviderNativeArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `defaults` of [`to_web_search_provider_native_args`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebSearchProviderNativeDefaults {
    pub max_uses: i64,
}

/// `toWebSearchProviderNativeArgs(input, defaults)`.
pub fn to_web_search_provider_native_args(
    input: &WebSearchInput,
    defaults: WebSearchProviderNativeDefaults,
) -> WebSearchProviderNativeArgs {
    WebSearchProviderNativeArgs {
        allowed_domains: input.allowed_domains.clone(),
        blocked_domains: input.blocked_domains.clone(),
        max_uses: Some(input.max_uses.unwrap_or(defaults.max_uses)),
        extra: Map::new(),
    }
}

pub fn web_search_source_schema() -> Schema {
    object([("title", string().optional()), ("url", string().min(1))]).strict()
}

/// The type inferred from [`web_search_source_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub url: String,
}

pub fn web_search_result_item_schema() -> Schema {
    object([
        ("title", string().optional()),
        ("url", string().min(1)),
        ("pageAge", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`web_search_result_item_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchResultItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_age: Option<String>,
}

fn web_search_model_usage_schema() -> Schema {
    object([
        ("inputTokens", number().optional()),
        ("outputTokens", number().optional()),
        ("totalTokens", number().optional()),
        ("cacheReadTokens", number().optional()),
        ("cacheWriteTokens", number().optional()),
        ("reasoningTokens", number().optional()),
        (
            "serverToolUse",
            object([
                ("webSearchRequests", number().optional()),
                ("webFetchRequests", number().optional()),
            ])
            .optional(),
        ),
    ])
    .strict()
}

/// The `serverToolUse` of [`WebSearchModelUsage`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchServerToolUse {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub web_search_requests: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub web_fetch_requests: Option<f64>,
}

/// The type inferred from `WebSearchModelUsageSchema`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchModelUsage {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub input_tokens: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub output_tokens: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub total_tokens: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub cache_read_tokens: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub cache_write_tokens: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub reasoning_tokens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_tool_use: Option<WebSearchServerToolUse>,
}

pub fn web_search_output_schema() -> Schema {
    object([
        ("query", string()),
        ("results", array(web_search_result_item_schema())),
        ("sources", array(web_search_source_schema())),
        ("summary", string().optional()),
        ("durationMs", number().nonnegative()),
        ("webSearchRequests", number().int().nonnegative().optional()),
        ("modelUsage", web_search_model_usage_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`web_search_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchOutput {
    pub query: String,
    pub results: Vec<WebSearchResultItem>,
    pub sources: Vec<WebSearchSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(with = "crate::events::session_events::js_number")]
    pub duration_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search_requests: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_usage: Option<WebSearchModelUsage>,
}

/// `WebSearchOutputJsonSchema`.
pub fn web_search_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&web_search_output_schema())
}

/// `WEBSEARCH_PROVIDER_NATIVE_SPEC`.
pub fn websearch_provider_native_spec() -> ProviderNativeToolSpec {
    ProviderNativeToolSpec {
        kind: ProviderNativeToolKind::ProviderNative,
        logical_name: "WebSearch".to_string(),
        provider_tool_name: "web_search".to_string(),
        provider_ids: None,
        args: None,
        fallback: ProviderNativeToolFallback::Disabled,
    }
}

/// `WEBSEARCH_TOOL_CONTRACT`.
pub fn websearch_tool_contract() -> ToolContractDeclaration {
    ToolContractDeclaration {
        capability: "web_search".to_string(),
        execution_mode: Some(ToolExecutionMode::Client),
        provider_native: None,
        input_schema: web_search_input_json_schema(),
        output_schema: web_search_output_json_schema(),
        strict: None,
        requires_user_interaction: None,
        permission: ToolPermissionSpec {
            permission: "websearch".to_string(),
            reason: "WebSearch performs read-only provider-native web searches through an internal model request".to_string(),
            risk_level: RiskLevel::Low,
            side_effect_scope: ToolSideEffectScope::Network,
            needs_approval: false,
            pattern_sources: vec![
                ToolPermissionPatternSource::ToolName,
                ToolPermissionPatternSource::Input,
                ToolPermissionPatternSource::Network,
            ],
            always_allow_pattern_sources: None,
            deny_priority: ToolDenyPriority::BeforeAsk,
            always_ask: None,
            ask_options: None,
        },
        result_budget: ToolResultBudget {
            max_inline_bytes: 10_000,
            max_model_bytes: 20_000,
            strategy: ToolResultBudgetStrategy::Truncate,
            preview: Some(ToolResultBudgetPreview {
                max_bytes: None,
                max_lines: Some(30),
                direction: Some(ToolResultPreviewDirection::Head),
            }),
            artifact: None,
        },
        timeout: ToolTimeoutPolicy::Timed {
            explicit_kind: false,
            policy: TimedToolTimeoutPolicy {
                default_ms: 60_000,
                max_ms: Some(120_000),
                allow_call_override: true,
                cleanup_grace_ms: None,
            },
        },
        cancellation: ToolCancellationPolicy {
            supported: true,
            cleanup: ToolCancellationCleanup::BestEffort,
            user_visible_message: "WebSearch was cancelled".to_string(),
        },
        trace: ToolTracePolicy {
            required: True,
            propagate_to_adapters: true,
            record_input: ToolTraceRecording::Full,
            record_output: ToolTraceRecording::Summary,
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(schema: JsonSchema) -> String {
        serde_json::to_string(&Value::Object(schema)).expect("serializes")
    }

    /// The golden text of `tool_websearch_input` in crates/zc-schema/tests/zod_golden.rs.
    #[test]
    fn the_input_json_schema_is_the_one_the_original_emits() {
        assert_eq!(
            text(web_search_input_json_schema()),
            r##"{"type":"object","properties":{"query":{"type":"string","minLength":2,"description":"The search query to use"},"allowed_domains":{"type":"array","items":{"type":"string"},"description":"Only include search results from these domains"},"blocked_domains":{"type":"array","items":{"type":"string"},"description":"Never include search results from these domains"}},"required":["query"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    /// Printed by `./x js lanes/f05/obs-tools.mjs lines` (websearch:WebSearchOutputJsonSchema).
    #[test]
    fn the_output_json_schema_is_the_one_the_original_emits() {
        assert_eq!(
            text(web_search_output_json_schema()),
            r##"{"type":"object","properties":{"query":{"type":"string"},"results":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"url":{"type":"string","minLength":1},"pageAge":{"type":"string"}},"required":["url"],"additionalProperties":false}},"sources":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"url":{"type":"string","minLength":1}},"required":["url"],"additionalProperties":false}},"summary":{"type":"string"},"durationMs":{"type":"number","minimum":0},"webSearchRequests":{"type":"integer","minimum":0},"modelUsage":{"type":"object","properties":{"inputTokens":{"type":"number"},"outputTokens":{"type":"number"},"totalTokens":{"type":"number"},"cacheReadTokens":{"type":"number"},"cacheWriteTokens":{"type":"number"},"reasoningTokens":{"type":"number"},"serverToolUse":{"type":"object","properties":{"webSearchRequests":{"type":"number"},"webFetchRequests":{"type":"number"}},"additionalProperties":false}},"additionalProperties":false}},"required":["query","results","sources","durationMs"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn the_input_refuses_both_domain_lists_and_bounds_max_uses() {
        let schema = web_search_input_schema();
        let accepts = |value: Value| zc_schema::zod3::safe_parse(&schema, &value).success;
        assert!(accepts(
            json!({ "query": "rust", "allowed_domains": ["a.com"], "blocked_domains": [] })
        ));
        assert!(accepts(json!({ "query": "rust", "maxUses": 8 })));
        assert!(!accepts(json!({ "query": "rust", "maxUses": 9 })));
        assert!(!accepts(json!({ "query": "r" })));
        let error = zc_schema::zod3::parse(
            &schema,
            &json!({ "query": "rust", "allowed_domains": ["a.com"], "blocked_domains": ["b.com"] }),
        )
        .expect_err("both lists");
        assert_eq!(
            error.issues[0].message,
            "allowed_domains and blocked_domains cannot both be specified"
        );
        assert_eq!(error.issues[0].path_string(), "blocked_domains");
    }

    #[test]
    fn provider_native_args_fill_the_default_max_uses() {
        let input = WebSearchInput {
            query: "q".to_string(),
            allowed_domains: Some(vec!["a.com".to_string()]),
            blocked_domains: None,
            max_uses: None,
        };
        let args = to_web_search_provider_native_args(
            &input,
            WebSearchProviderNativeDefaults { max_uses: 5 },
        );
        assert_eq!(
            serde_json::to_value(&args).expect("writes"),
            json!({ "allowedDomains": ["a.com"], "maxUses": 5 })
        );
    }

    #[test]
    fn the_contract_carries_the_json_schemas() {
        let contract = websearch_tool_contract();
        assert_eq!(contract.input_schema, web_search_input_json_schema());
        assert_eq!(
            serde_json::to_value(&contract.timeout).expect("writes"),
            json!({ "defaultMs": 60000, "maxMs": 120000, "allowCallOverride": true })
        );
        assert_eq!(
            websearch_provider_native_spec().provider_tool_name,
            "web_search"
        );
    }
}
