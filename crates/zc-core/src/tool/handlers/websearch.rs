//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/websearch.ts` (225 lines):
//! `webSearchToolEntry`, a web search run as one provider-native `web_search` call inside an
//! inner streamed model request.
//!
//! Differences:
//! - The model description is built when the entry is built (`built_in_tools` builds the list
//!   on demand), not by a getter on every read; the month is the local month (`localtime_r`).
//! - The session `Model` is reached through `ToolModelPort::model`; a model port that wraps no
//!   session model (a test double) takes the original's "does not support" branch.
//! - Thrown errors are `CoreError`s with the original's type, message, context and
//!   `recoverable`.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::ToolSideEffectScope;
use zc_contracts::tools::websearch::{
    WebSearchInput, web_search_input_json_schema, web_search_input_schema,
    web_search_output_json_schema, web_search_output_schema, websearch_tool_contract,
};

use super::websearch_results::format_web_search_model_content;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const WEBSEARCH_TOOL_NAME: &str = "WebSearch";
const PROVIDER_WEBSEARCH_TOOL_NAME: &str = "web_search";
const DEFAULT_TIMEOUT_MS: i64 = 60_000;
const DEFAULT_MAX_USES: i64 = 8;

const WEBSEARCH_MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The local month (0 to 11) and full year of `now_seconds` (`getMonth`, `getFullYear`).
fn local_month_and_year(now_seconds: i64) -> (usize, i64) {
    let time = now_seconds as libc::time_t;
    // SAFETY: `tm` is plain data written whole by `localtime_r`; both pointers are valid for
    // the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let filled = unsafe { !libc::localtime_r(&time, &mut tm).is_null() };
    if !filled {
        return (0, 1970);
    }
    (
        tm.tm_mon.clamp(0, 11) as usize,
        i64::from(tm.tm_year) + 1900,
    )
}

/// `buildWebSearchProviderDescription(now)`; `now_seconds` is the Unix time of `now`.
pub fn build_web_search_provider_description(now_seconds: i64) -> String {
    let (month, year) = local_month_and_year(now_seconds);
    let current_month = format!("{} {}", WEBSEARCH_MONTH_NAMES[month], year);
    [
        "Search the web. Returns result blocks with titles and URLs. US-only.".to_string(),
        String::new(),
        format!(
            "- The current month is {current_month} \u{2014} use this when searching for recent information."
        ),
        "- `allowed_domains` / `blocked_domains` filter results.".to_string(),
        "- After answering from results, end with a \"Sources:\" list of the URLs you used as markdown links."
            .to_string(),
    ]
    .join("\n")
}

fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn error_context(context: &ToolExecutionContext) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        "toolCallId".to_string(),
        Value::String(context.tool_call_id.clone()),
    );
    map.insert(
        "toolName".to_string(),
        Value::String(WEBSEARCH_TOOL_NAME.to_string()),
    );
    map
}

/// The handler (`webSearchHandler`).
fn web_search_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&web_search_input_schema(), input).map_err(|error| {
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.to_string(),
            None::<CreateCoreErrorOptions>,
        ))
    })?;
    let input: WebSearchInput = serde_json::from_value(parsed).map_err(|error| {
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.to_string(),
            None::<CreateCoreErrorOptions>,
        ))
    })?;
    let started_at = now_ms();
    let Some(model) = context.model.as_ref() else {
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Model is required for WebSearch",
            Some(CreateCoreErrorOptions {
                context: Some(error_context(context)),
                recoverable: Some(false),
                ..Default::default()
            }),
        )));
    };
    // The original's `if (!supports) throw;` with the supported branch first. A model port that
    // wraps no session model reads as a model without native web search.
    if let Some(model) = model.model()
        && model.properties().supports_native_web_search
    {
        let result = stream_web_search(&model, &input, context)?;
        let output = super::websearch_results::build_web_search_output(
            &input,
            &result,
            started_at,
            now_ms(),
        );
        return serde_json::to_value(output).map_err(|error| {
            Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                &error.to_string(),
                None::<CreateCoreErrorOptions>,
            ))
        });
    }

    Err(Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        "Current model does not support native WebSearch",
        Some(CreateCoreErrorOptions {
            context: Some(error_context(context)),
            recoverable: Some(true),
            ..Default::default()
        }),
    )))
}

/// The inner streamed request of the handler and `collectWebSearchStreamResult`.
fn stream_web_search(
    model: &Arc<dyn zc_contracts::model::model::Model>,
    input: &WebSearchInput,
    context: &ToolExecutionContext,
) -> Result<zc_contracts::model::index::ModelTextResult, ToolError> {
    use zc_contracts::model::index::{
        ModelInputMessage, ModelMessageRole, ModelStreamEvent, ModelTextResult, ModelUsage,
    };
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{ModelOptions, ModelRequest};
    use zc_contracts::telemetry::index::{ModelApiCallObservation, ModelApiOperation};

    use serde_json::json;

    use super::websearch_support::web_search_trace_from_context;
    use crate::model::auxiliary_model_options::auxiliary_model_options;

    let message = |role: ModelMessageRole, text: String| ModelInputMessage {
        role,
        content: ModelMessageContent::Text(text),
        cache_control: None,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    };
    let auxiliary = auxiliary_model_options(&**model);
    let request = ModelRequest {
        messages: vec![
            message(
                ModelMessageRole::System,
                "You are an assistant for performing a web search tool use.".to_string(),
            ),
            message(
                ModelMessageRole::User,
                format!("Perform a web search for the query: {}", input.query),
            ),
        ],
        tools: Some(vec![create_provider_native_web_search_contract(input)]),
        // BigModel's Anthropic-compatible endpoint rejects a named forced web_search
        // tool_choice (1210); the choice stays automatic and the single-tool request and the
        // prompt trigger the provider-native search.
        options: Some(ModelOptions {
            max_output_tokens: Some(4096.min(model.option_specs().max_output_tokens.max as i64)),
            ..auxiliary
        }),
        cancel: Some(context.cancel.clone()),
        ..Default::default()
    };

    // The non-streaming JSON of BigModel's Anthropic-compatible endpoint returns the
    // provider's inner web_search result as a bare assistant-side tool_result, which fails
    // the SDK's schema validation; the streamed path reuses the SSE compat.
    let mut metadata = Map::new();
    // An undefined `turnId` of the original is an absent key here.
    metadata.insert("traceId".to_string(), json!(context.trace_id));
    metadata.insert("sessionId".to_string(), json!(context.session_id));
    if let Some(turn_id) = &context.turn_id {
        metadata.insert("turnId".to_string(), json!(turn_id));
    }
    metadata.insert("toolCallId".to_string(), json!(context.tool_call_id));
    metadata.insert("toolName".to_string(), json!(WEBSEARCH_TOOL_NAME));
    metadata.insert("querySource".to_string(), json!("web_search_tool"));
    let invocation = ModelInvocationContext {
        metadata: Some(metadata),
        model_call: Some(ModelApiCallObservation {
            operation: Some(ModelApiOperation::WebSearch),
            ..Default::default()
        }),
        // No statusSink here: the executor's context.model already carries the default
        // session event outlet.
        trace_context: Some(web_search_trace_from_context(context)),
        ..Default::default()
    };
    let to_error = |error: zc_contracts::model::index::ModelProtocolError| -> ToolError {
        Box::new(normalize_stream_error(&json!(error.to_string())))
    };
    let mut events = model.stream_text(&request, &invocation).map_err(to_error)?;

    let mut text = String::new();
    let mut finish_reason = "unknown".to_string();
    let mut provider_metadata: Option<Map<String, Value>> = None;
    let mut usage = ModelUsage::default();
    let mut tool_calls = Vec::new();
    while let Some(event) = events.next(&context.cancel).map_err(to_error)? {
        match event {
            ModelStreamEvent::TextDelta { text: delta, .. } => text.push_str(&delta),
            ModelStreamEvent::ToolCall { tool_call } => tool_calls.push(tool_call),
            ModelStreamEvent::Finish {
                finish_reason: reason,
                usage: event_usage,
                provider_metadata: metadata,
            } => {
                finish_reason = reason;
                usage = event_usage;
                provider_metadata = metadata;
            }
            ModelStreamEvent::Error { error } => {
                return Err(Box::new(normalize_stream_error(&error)));
            }
            _ => {}
        }
    }

    Ok(ModelTextResult {
        finish_reason,
        provider_metadata,
        text,
        tool_calls: if tool_calls.is_empty() {
            None
        } else {
            Some(tool_calls)
        },
        usage,
        reasoning: None,
        tool_results: None,
        sources: None,
    })
}

/// `createProviderNativeWebSearchContract(input)`.
fn create_provider_native_web_search_contract(
    input: &WebSearchInput,
) -> zc_contracts::model::index::ModelToolContract {
    use zc_contracts::tools::contract::ToolExecutionMode;
    use zc_contracts::tools::websearch::{
        WebSearchProviderNativeDefaults, to_web_search_provider_native_args,
        websearch_provider_native_spec,
    };

    let args = to_web_search_provider_native_args(
        input,
        WebSearchProviderNativeDefaults {
            max_uses: DEFAULT_MAX_USES,
        },
    );
    use serde_json::json;

    zc_contracts::model::index::ModelToolContract {
        defer_loading: None,
        name: PROVIDER_WEBSEARCH_TOOL_NAME.to_string(),
        description: Some(
            "Provider-native web search used internally by the WebSearch tool".to_string(),
        ),
        capability: Some("web_search".to_string()),
        execution_mode: Some(ToolExecutionMode::ProviderNative),
        provider_native: Some(zc_contracts::tools::contract::ProviderNativeToolSpec {
            args: serde_json::to_value(args)
                .ok()
                .and_then(|args| args.as_object().cloned()),
            ..websearch_provider_native_spec()
        }),
        input_schema: json!({
            "type": "object",
            "properties": { "query": { "type": "string" } },
            "required": ["query"],
        })
        .as_object()
        .cloned()
        .unwrap_or_default(),
        output_schema: json!({ "type": "object" }).as_object().cloned(),
        strict: None,
        read_only: None,
        destructive: None,
        concurrent_safe: None,
        requires_user_interaction: None,
        max_output_bytes: None,
        timeout_ms: None,
        needs_approval: None,
        side_effect_scope: None,
        permission: None,
        result_budget: None,
        execute: None,
    }
}

/// `normalizeStreamError(error)`: an error event's payload is not a JavaScript `Error` in the
/// port, so every one becomes the original's `model_error`.
fn normalize_stream_error(error: &Value) -> zc_contracts::errors::index::CoreError {
    let mut context = Map::new();
    context.insert("error".to_string(), error.clone());
    create_core_error(
        CoreErrorType::ModelError,
        "WebSearch stream failed",
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..Default::default()
        }),
    )
}

/// `webSearchToolEntry`.
pub fn web_search_tool_entry() -> ToolEntry {
    let mut declaration = websearch_tool_contract();
    declaration.provider_native = None;
    declaration.input_schema = web_search_input_json_schema();
    declaration.output_schema = web_search_output_json_schema();
    ToolEntry {
        declaration,
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: Some("search the web for current information".to_string()),
            name: WEBSEARCH_TOOL_NAME.to_string(),
            // A fixed month would let the model-visible description go stale; it is rebuilt
            // whenever the entry is built.
            description: Some(build_web_search_provider_description(now_seconds())),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(DEFAULT_TIMEOUT_MS),
            max_output_bytes: Some(20_000),
            side_effect_scope: ToolSideEffectScope::Network,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(web_search_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_web_search_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(web_search_input_schema()),
        runtime_output_schema: Some(web_search_output_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;
    use zc_contracts::model::index::ModelTextResult;

    use crate::tool::handlers::websearch_results::build_web_search_output;

    /// lanes/t7/websearch_probe.ts, line `desc` (5 lines) and the original's texts.
    #[test]
    fn the_description_has_the_original_lines() {
        let description = build_web_search_provider_description(1_765_281_600);
        let lines: Vec<&str> = description.split('\n').collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(
            lines[0],
            "Search the web. Returns result blocks with titles and URLs. US-only."
        );
        assert!(lines[2].starts_with("- The current month is "));
        assert!(lines[2].ends_with(" \u{2014} use this when searching for recent information."));
        assert_eq!(
            lines[4],
            "- After answering from results, end with a \"Sources:\" list of the URLs you used as markdown links."
        );
    }

    /// lanes/t7/websearch_probe.ts, lines `noModel` and `noNative`: a session model without
    /// native web search takes the "does not support" branch.
    #[test]
    fn a_model_without_native_search_is_refused() {
        use zc_rt::CancelToken;

        use crate::tool::types::test_model::SessionModelPort;
        let shown = |context: &ToolExecutionContext| {
            // The probe's query "q" fails this handler's own input parse (min 2 characters; the
            // original's handler does not parse), so the test asks "qq".
            let error = web_search_handler(&json!({ "query": "qq" }), context).unwrap_err();
            format!(
                "{}|{}|{}",
                error.type_.as_str(),
                error.message,
                error.recoverable
            )
        };
        let mut context = ToolExecutionContext::new("c1", "s", "w", "w", CancelToken::new());
        assert_eq!(
            shown(&context),
            "configuration_error|Model is required for WebSearch|false"
        );
        context.model = Some(Arc::new(SessionModelPort::new("p", "m")));
        assert_eq!(
            shown(&context),
            "configuration_error|Current model does not support native WebSearch|true"
        );
    }

    /// lanes/t7/websearch_probe.ts, lines `out`, `fmt`, `fmtEmpty`, `fmtBad`.
    #[test]
    fn output_and_model_content_match_the_original() {
        let result: ModelTextResult = serde_json::from_value(json!({
            "text": "  See [Doc A](https://a.example/x) and ![img](https://img.example/i.png) and [B](http://B.example/y).  ",
            "finishReason": "stop",
            "usage": { "inputTokens": 3, "serverToolUse": { "webSearchRequests": 2 } },
            "sources": [
                { "type": "source", "sourceType": "url", "url": "https://src.example/s", "title": "Src" },
                { "type": "source", "sourceType": "document", "url": "https://doc.example", "title": "D" }
            ],
            "toolResults": [{ "id": "t", "name": "web_search", "input": {}, "output": [
                { "type": "web_search_result", "url": "https://a.example/x", "title": "A", "pageAge": "1d" },
                { "type": "other", "url": "https://skip.example" },
                { "content": [{ "url": "https://c.example/z", "title": "" }] },
                { "sources": [{ "url": "https://A.EXAMPLE/x" }] }
            ] }]
        }))
        .unwrap();
        let input = WebSearchInput {
            query: "q".to_string(),
            allowed_domains: None,
            blocked_domains: None,
            max_uses: None,
        };
        let out = build_web_search_output(&input, &result, 100, 107);
        assert_eq!(out.duration_ms, 7.0);
        let mut value = serde_json::to_value(&out).unwrap();
        value.as_object_mut().unwrap().remove("durationMs");
        assert_eq!(
            value,
            json!({"query":"q","results":[{"url":"https://a.example/x","title":"A","pageAge":"1d"},{"url":"https://c.example/z"}],"sources":[{"url":"https://src.example/s","title":"Src"},{"url":"https://a.example/x","title":"A"},{"url":"https://c.example/z"},{"url":"https://skip.example"},{"url":"http://B.example/y","title":"B"}],"summary":"See [Doc A](https://a.example/x) and ![img](https://img.example/i.png) and [B](http://B.example/y).","webSearchRequests":2,"modelUsage":{"inputTokens":3,"serverToolUse":{"webSearchRequests":2}}})
        );
        assert_eq!(
            format_web_search_model_content(&serde_json::to_value(&out).unwrap()),
            "Web search results for query: \"q\"\n\nSummary:\nSee [Doc A](https://a.example/x) and ![img](https://img.example/i.png) and [B](http://B.example/y).\n\nLinks:\n- [Src](https://src.example/s)\n- [A](https://a.example/x)\n- [https://c.example/z](https://c.example/z)\n- [https://skip.example](https://skip.example)\n- [B](http://B.example/y)\n\nREMINDER: You MUST include the sources above in your response to the user using markdown hyperlinks."
        );
        assert_eq!(
            format_web_search_model_content(
                &json!({ "query": "z", "results": [], "sources": [], "durationMs": 0 })
            ),
            "Web search results for query: \"z\"\n\nLinks:\n- No links found.\n\nREMINDER: You MUST include the sources above in your response to the user using markdown hyperlinks."
        );
        assert_eq!(
            format_web_search_model_content(&json!({ "nope": 1 })),
            "{\"nope\":1}"
        );
    }
}
