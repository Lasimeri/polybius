//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/websearch-results.ts` (186 lines):
//! the WebSearch output built from the inner model result, and its model-facing text.
//!
//! Differences: `durationMs` takes the caller's clock (`now_ms`) instead of `Date.now()`; a
//! failed `safeParse` serializes the raw output with `serde_json` (`JSON.stringify`).

use std::collections::HashSet;
use std::sync::OnceLock;

use serde_json::Value;
use zc_contracts::model::index::{
    ModelMessageContent, ModelSource, ModelSourceKind, ModelTextResult, ModelToolResult,
    ModelUsage, model_message_content_to_text,
};
use zc_contracts::tools::websearch::{
    WebSearchInput, WebSearchModelUsage, WebSearchOutput, WebSearchResultItem,
    WebSearchServerToolUse, WebSearchSource, web_search_output_schema,
};
use zc_regex::JsRegex;

const MAX_SOURCE_LINKS: usize = 20;

/// `buildWebSearchOutput(input, result, startedAt)`.
pub fn build_web_search_output(
    input: &WebSearchInput,
    result: &ModelTextResult,
    started_at: i64,
    now_ms: i64,
) -> WebSearchOutput {
    let results = dedupe_results(extract_results(result.tool_results.as_deref()));
    let trimmed = result.text.trim_matches(zc_json::number::is_js_whitespace);
    let summary = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    };
    let mut all = extract_sources_from_model_sources(result.sources.as_deref());
    all.extend(extract_sources_from_results(&results));
    all.extend(extract_sources_from_tool_results(
        result.tool_results.as_deref(),
    ));
    all.extend(extract_sources_from_summary(summary.as_deref()));
    let sources = dedupe_sources(all);
    let model_usage = if has_model_usage(&result.usage) {
        Some(to_web_search_model_usage(&result.usage))
    } else {
        None
    };

    WebSearchOutput {
        query: input.query.clone(),
        results,
        sources,
        summary,
        duration_ms: (now_ms - started_at) as f64,
        web_search_requests: result
            .usage
            .server_tool_use
            .as_ref()
            .and_then(|usage| usage.web_search_requests),
        model_usage,
    }
}

fn to_web_search_model_usage(usage: &ModelUsage) -> WebSearchModelUsage {
    let number = |value: Option<i64>| value.map(|value| value as f64);
    WebSearchModelUsage {
        input_tokens: number(usage.input_tokens),
        output_tokens: number(usage.output_tokens),
        total_tokens: number(usage.total_tokens),
        cache_read_tokens: number(usage.cache_read_tokens),
        cache_write_tokens: number(usage.cache_write_tokens),
        reasoning_tokens: number(usage.reasoning_tokens),
        server_tool_use: usage
            .server_tool_use
            .as_ref()
            .map(|server| WebSearchServerToolUse {
                web_search_requests: number(server.web_search_requests),
                web_fetch_requests: number(server.web_fetch_requests),
            }),
    }
}

/// `formatWebSearchModelContent(output)`.
pub fn format_web_search_model_content(output: &Value) -> String {
    let parsed = zc_schema::zod3::parse(&web_search_output_schema(), output)
        .ok()
        .and_then(|parsed| serde_json::from_value::<WebSearchOutput>(parsed).ok());
    let Some(data) = parsed else {
        return model_message_content_to_text(&ModelMessageContent::Text(
            serde_json::to_string(output).unwrap_or_default(),
        ));
    };

    let mut all = data.sources.clone();
    all.extend(extract_sources_from_results(&data.results));
    let links: Vec<WebSearchSource> = dedupe_sources(all)
        .into_iter()
        .take(MAX_SOURCE_LINKS)
        .collect();
    let mut lines: Vec<String> = vec![
        format!("Web search results for query: \"{}\"", data.query),
        String::new(),
    ];

    if let Some(summary) = data.summary.as_ref().filter(|summary| !summary.is_empty()) {
        lines.extend(["Summary:".to_string(), summary.clone(), String::new()]);
    }

    if !links.is_empty() {
        lines.push("Links:".to_string());
        for source in &links {
            lines.push(format!(
                "- [{}]({})",
                source.title.as_deref().unwrap_or(&source.url),
                source.url
            ));
        }
    } else {
        lines.extend(["Links:".to_string(), "- No links found.".to_string()]);
    }

    lines.extend([
        String::new(),
        "REMINDER: You MUST include the sources above in your response to the user using markdown hyperlinks."
            .to_string(),
    ]);
    lines
        .join("\n")
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_string()
}

fn extract_results(tool_results: Option<&[ModelToolResult]>) -> Vec<WebSearchResultItem> {
    tool_results
        .unwrap_or_default()
        .iter()
        .flat_map(|tool_result| collect_results(&tool_result.output))
        .collect()
}

fn collect_results(value: &Value) -> Vec<WebSearchResultItem> {
    if let Value::Array(items) = value {
        return items.iter().flat_map(collect_results).collect();
    }
    let Value::Object(record) = value else {
        return Vec::new();
    };

    let url = string_value(record.get("url"));
    let type_ = string_value(record.get("type"));
    if let Some(url) = url
        && (type_.is_none()
            || type_.as_deref() == Some("web_search_result")
            || type_.as_deref() == Some("url"))
    {
        return vec![WebSearchResultItem {
            url,
            title: nullable_string(record.get("title")),
            page_age: nullable_string(record.get("pageAge")),
        }];
    }

    if let Some(Value::Array(content)) = record.get("content") {
        return content.iter().flat_map(collect_results).collect();
    }
    if let Some(Value::Array(sources)) = record.get("sources") {
        return sources.iter().flat_map(collect_results).collect();
    }
    Vec::new()
}

fn extract_sources_from_model_sources(sources: Option<&[ModelSource]>) -> Vec<WebSearchSource> {
    sources
        .unwrap_or_default()
        .iter()
        .filter(|source| source.source_type == ModelSourceKind::Url && source.url.is_some())
        .map(|source| WebSearchSource {
            url: source.url.clone().unwrap_or_default(),
            title: source.title.clone(),
        })
        .collect()
}

fn extract_sources_from_results(results: &[WebSearchResultItem]) -> Vec<WebSearchSource> {
    results
        .iter()
        .map(|result| WebSearchSource {
            url: result.url.clone(),
            title: result.title.clone(),
        })
        .collect()
}

fn extract_sources_from_tool_results(
    tool_results: Option<&[ModelToolResult]>,
) -> Vec<WebSearchSource> {
    tool_results
        .unwrap_or_default()
        .iter()
        .flat_map(|tool_result| collect_sources(&tool_result.output))
        .collect()
}

fn markdown_link_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(r"\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)", "g")
            .expect("the markdown link pattern is valid")
    })
}

fn extract_sources_from_summary(summary: Option<&str>) -> Vec<WebSearchSource> {
    let Some(summary) = summary.filter(|summary| !summary.is_empty()) else {
        return Vec::new();
    };

    // Since WebSearch's inner request streams, the provider's citations sometimes appear only
    // in the summary markdown and never reach ModelStreamEvent as sources or toolResults.
    let mut sources: Vec<WebSearchSource> = Vec::new();
    for captures in markdown_link_pattern().captures_iter(summary) {
        let start = captures.whole().start();
        if start > 0 && summary.as_bytes()[start - 1] == b'!' {
            continue;
        }
        let title = captures.get(1).map(|title| {
            title
                .as_str()
                .trim_matches(zc_json::number::is_js_whitespace)
        });
        let url = captures
            .get(2)
            .map(|url| url.as_str().trim_matches(zc_json::number::is_js_whitespace))
            .filter(|url| !url.is_empty());
        let Some(url) = url else {
            continue;
        };
        sources.push(WebSearchSource {
            url: url.to_string(),
            title: title.filter(|title| !title.is_empty()).map(str::to_string),
        });
    }

    sources
}

fn collect_sources(value: &Value) -> Vec<WebSearchSource> {
    if let Value::Array(items) = value {
        return items.iter().flat_map(collect_sources).collect();
    }
    let Value::Object(record) = value else {
        return Vec::new();
    };

    if let Some(url) = string_value(record.get("url")) {
        return vec![WebSearchSource {
            url,
            title: nullable_string(record.get("title")),
        }];
    }
    if let Some(Value::Array(content)) = record.get("content") {
        return content.iter().flat_map(collect_sources).collect();
    }
    if let Some(Value::Array(sources)) = record.get("sources") {
        return sources.iter().flat_map(collect_sources).collect();
    }
    Vec::new()
}

/// JavaScript's `toLowerCase` for the dedupe keys.
fn js_lower(text: &str) -> String {
    text.to_lowercase()
}

fn dedupe_results(results: Vec<WebSearchResultItem>) -> Vec<WebSearchResultItem> {
    let mut seen: HashSet<String> = HashSet::new();
    results
        .into_iter()
        .filter(|result| seen.insert(js_lower(&result.url)))
        .collect()
}

fn dedupe_sources(sources: Vec<WebSearchSource>) -> Vec<WebSearchSource> {
    let mut seen: HashSet<String> = HashSet::new();
    sources
        .into_iter()
        .filter(|source| seen.insert(js_lower(&source.url)))
        .collect()
}

fn has_model_usage(usage: &ModelUsage) -> bool {
    usage.input_tokens.is_some()
        || usage.output_tokens.is_some()
        || usage.total_tokens.is_some()
        || usage.cache_read_tokens.is_some()
        || usage.cache_write_tokens.is_some()
        || usage.reasoning_tokens.is_some()
        || usage
            .server_tool_use
            .as_ref()
            .is_some_and(|server| server.web_search_requests.is_some())
        || usage
            .server_tool_use
            .as_ref()
            .is_some_and(|server| server.web_fetch_requests.is_some())
}

fn nullable_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn string_value(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}
