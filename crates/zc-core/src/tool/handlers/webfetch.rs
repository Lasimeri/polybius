//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch.ts`: the WebFetch tool. A
//! call fetches a public URL (HTTP upgraded to HTTPS, through the context's HTTP client port),
//! turns the page into markdown and answers the call's prompt from it with the session's model;
//! a redirect to another host and an HTTP error are answered with the original's texts. Pages
//! are cached for 15 minutes per URL (`webfetch_cache`).
//!
//! The permission service asks before WebFetch in build and edit mode (`mode.build.sideEffect`,
//! it reaches the network) unless the URL is one of the preapproved documentation hosts
//! (`tool.webfetch.preapproved`); guarded and yolo modes run it without a question
//! (`mode.yolo`); plan mode asks as build mode does.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultArtifactRetention, ToolResultBudget, ToolResultBudgetArtifact,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_contracts::tools::webfetch::{
    WebFetchInput, WebFetchOutput, web_fetch_input_json_schema, web_fetch_input_schema,
    web_fetch_output_json_schema, web_fetch_output_schema,
};

use crate::tool::handlers::webfetch_cache::{
    clear_web_fetch_cache_for_tests as clear_content_cache, get_web_fetch_cache,
    put_web_fetch_cache,
};
use crate::tool::handlers::webfetch_constants::{
    DEFAULT_WEBFETCH_TIMEOUT_MS, MAX_WEBFETCH_MODEL_BYTES, WEBFETCH_TOOL_NAME,
};
use crate::tool::handlers::webfetch_errors::{WebFetchErrorCode, fields, web_fetch_error};
use crate::tool::handlers::webfetch_network::fetch_and_extract_content;
use crate::tool::handlers::webfetch_processing::process_fetched_content;
use crate::tool::handlers::webfetch_trace::now_ms;
use crate::tool::handlers::webfetch_types::{
    FetchAndExtractContentResult, HttpErrorFetchContent, RedirectFetchContent,
};
use crate::tool::handlers::webfetch_url::normalize_web_fetch_url;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};
use crate::tool::webfetch_preapproved::is_web_fetch_preapproved_url;

/// Empties the page cache (tests).
pub fn clear_web_fetch_cache_for_tests() {
    clear_content_cache();
}

/// The provider description.
fn web_fetch_description() -> String {
    [
        "Fetches a URL, converts the page to markdown, and answers `prompt` against it using a small fast model.",
        "",
        "- Fails on authenticated/private URLs \u{2014} use an authenticated MCP tool or `gh` for those instead.",
        "- HTTP is upgraded to HTTPS. Cross-host redirects are returned to you rather than followed; call again with the redirect URL.",
        "- Responses are cached for 15 minutes per URL.",
    ]
    .join("\n")
}

/// The handler.
pub fn web_fetch_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&web_fetch_input_schema(), input)
        .map_err(|error| invalid_input(&error.to_string()))?;
    let parsed: WebFetchInput =
        serde_json::from_value(parsed).map_err(|error| invalid_input(&error.to_string()))?;
    let started_at = now_ms();
    let normalized_url = normalize_web_fetch_url(&parsed.url)?;
    let cache_key = parsed.url.clone();
    let cached = get_web_fetch_cache(&cache_key);
    let cache_hit = cached.is_some();
    let preapproved_url = is_web_fetch_preapproved_url(&parsed.url);
    let fetched = match cached {
        Some(content) => FetchAndExtractContentResult::Content(content),
        None => fetch_and_extract_content(context, &cache_key, normalized_url)?,
    };
    let fetched = match fetched {
        FetchAndExtractContentResult::Redirect(redirect) => {
            return to_value(format_redirect_output(
                &parsed,
                &redirect,
                elapsed(started_at),
            ));
        }
        FetchAndExtractContentResult::HttpError(error) => {
            return to_value(format_http_error_output(&error, elapsed(started_at)));
        }
        FetchAndExtractContentResult::Content(content) => content,
    };
    if !cache_hit {
        put_web_fetch_cache(&cache_key, fetched.clone());
    }
    let processing = process_fetched_content(&parsed, &fetched, context, preapproved_url)?;
    to_value(WebFetchOutput {
        url: parsed.url.clone(),
        final_url: fetched.final_url.clone(),
        status: fetched.status,
        status_text: http_status_text(fetched.status, &fetched.status_text),
        content_type: fetched.content_type.clone(),
        bytes: fetched.bytes,
        duration_ms: elapsed(started_at),
        result: processing.result,
        cache_hit,
        redirects: fetched.redirects.clone(),
        artifact_uri: fetched.artifact_uri.clone(),
        artifact_path: fetched.artifact_path.clone(),
        truncated: processing.truncated,
    })
}

fn elapsed(started_at: i64) -> i64 {
    (now_ms() - started_at).max(0)
}

fn format_redirect_output(
    input: &WebFetchInput,
    redirect: &RedirectFetchContent,
    duration_ms: i64,
) -> WebFetchOutput {
    let status_text = http_status_text(redirect.status, &redirect.status_text);
    let result = [
        "REDIRECT DETECTED: The URL redirects to a different host.".to_string(),
        String::new(),
        format!("Original URL: {}", redirect.original_url),
        format!("Redirect URL: {}", redirect.redirect_url),
        format!("Status: {} {status_text}", redirect.status),
        String::new(),
        "To complete your request, I need to fetch content from the redirected URL. Please use WebFetch again with these parameters:".to_string(),
        format!("- url: \"{}\"", redirect.redirect_url),
        format!("- prompt: \"{}\"", input.prompt),
    ]
    .join("\n");
    WebFetchOutput {
        url: input.url.clone(),
        final_url: redirect.original_url.clone(),
        status: redirect.status,
        status_text,
        content_type: "text/plain".to_string(),
        bytes: result.len() as i64,
        duration_ms,
        result,
        cache_hit: false,
        redirects: redirect.redirects.clone(),
        artifact_uri: None,
        artifact_path: None,
        truncated: false,
    }
}

fn format_http_error_output(error: &HttpErrorFetchContent, duration_ms: i64) -> WebFetchOutput {
    let status_text = http_status_text(error.status, &error.status_text);
    let retry_after = error
        .retry_after
        .as_ref()
        .map_or_else(String::new, |value| format!("\nRetry-After: {value}"));
    let result = [
        format!(
            "The server returned HTTP {} {status_text}.{retry_after}",
            error.status
        ),
        String::new(),
        "The response body was not retrieved. If this URL requires authentication, use an authenticated tool (e.g. `gh` for GitHub, or an MCP-provided fetch tool) instead of WebFetch.".to_string(),
    ]
    .join("\n");
    WebFetchOutput {
        url: error.original_url.clone(),
        final_url: error.final_url.clone(),
        status: error.status,
        status_text,
        content_type: "text/plain".to_string(),
        bytes: 0,
        duration_ms,
        result,
        cache_hit: false,
        redirects: error.redirects.clone(),
        artifact_uri: None,
        artifact_path: None,
        truncated: false,
    }
}

/// The status text: the response's (trimmed), else node's `STATUS_CODES` text, else
/// `Unknown Status`.
fn http_status_text(status: i64, status_text: &str) -> String {
    let trimmed = status_text.trim_matches(zc_json::number::is_js_whitespace);
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    node_status_code_text(status)
        .unwrap_or("Unknown Status")
        .to_string()
}

/// node's `http.STATUS_CODES` (lanes/t3/webfetch_probe.ts, `status codes` line).
fn node_status_code_text(status: i64) -> Option<&'static str> {
    Some(match status {
        100 => "Continue",
        101 => "Switching Protocols",
        102 => "Processing",
        103 => "Early Hints",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        208 => "Already Reported",
        226 => "IM Used",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a Teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Entity",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        509 => "Bandwidth Limit Exceeded",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => return None,
    })
}

/// The WebFetch entry.
pub fn web_fetch_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability:
                "Fetch a public URL, convert readable content to markdown, and answer a prompt from it"
                    .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: web_fetch_input_json_schema(),
            output_schema: web_fetch_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "webfetch".to_string(),
                reason: "WebFetch performs an outbound network GET request to the requested domain"
                    .to_string(),
                risk_level: RiskLevel::Medium,
                side_effect_scope: ToolSideEffectScope::Network,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::Network],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::Network]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_WEBFETCH_MODEL_BYTES,
                max_model_bytes: MAX_WEBFETCH_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Artifact,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_WEBFETCH_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: Some(ToolResultBudgetArtifact {
                    enabled: true,
                    retention: Some(ToolResultArtifactRetention::Session),
                }),
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: DEFAULT_WEBFETCH_TIMEOUT_MS,
                    max_ms: Some(DEFAULT_WEBFETCH_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::BestEffort,
                user_visible_message: "WebFetch was cancelled before the page could be processed"
                    .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: true,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: Some("fetch and extract content from a URL".to_string()),
            name: WEBFETCH_TOOL_NAME.to_string(),
            description: Some(web_fetch_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(DEFAULT_WEBFETCH_TIMEOUT_MS),
            max_output_bytes: Some(MAX_WEBFETCH_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Network,
            risk_level: RiskLevel::Medium,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(web_fetch_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_web_fetch_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(web_fetch_input_schema()),
        runtime_output_schema: Some(web_fetch_output_schema()),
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

/// What the model reads: the result of an output, a string as it is, anything else as JSON.
pub fn format_web_fetch_model_content(output: &Value) -> String {
    if let (Some(result), Some(_)) = (
        output.get("result").and_then(Value::as_str),
        output.get("finalUrl").and_then(Value::as_str),
    ) {
        return result.to_string();
    }
    match output {
        Value::String(text) => text.clone(),
        other => zc_json::stringify::to_string(other),
    }
}

fn invalid_input(detail: &str) -> ToolError {
    web_fetch_error(
        WebFetchErrorCode::InvalidUrl,
        &format!("WebFetch input is invalid: {detail}"),
        fields(&[]),
        None,
    )
}

fn to_value(output: WebFetchOutput) -> Result<Value, ToolError> {
    serde_json::to_value(output).map_err(|error| invalid_input(&error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::webfetch_errors::web_fetch_error_code;
    use crate::tool::types::ToolModelPort;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::http_client_port::{
        HttpClientErrorCode, HttpClientErrorDetails, HttpClientPort, HttpClientPortError,
        HttpClientRequest, HttpClientResponse, HttpClientRunOptions, create_http_client_error,
    };
    use zc_contracts::model::index::ModelInputMessage;
    use zc_rt::CancelToken;

    /// The page cache is process-wide: the handler tests run one after the other.
    static SERIAL: Mutex<()> = Mutex::new(());

    type Route = Result<
        (
            i64,
            &'static str,
            Vec<(&'static str, &'static str)>,
            &'static str,
        ),
        HttpClientPortError,
    >;

    /// A scripted HTTP client port: one answer per URL, every request recorded.
    struct Port {
        routes: HashMap<String, Route>,
        seen: Mutex<Vec<HttpClientRequest>>,
    }

    impl HttpClientPort for Port {
        fn request(
            &self,
            request: &HttpClientRequest,
            _options: &HttpClientRunOptions,
            _cancel: &CancelToken,
        ) -> Result<HttpClientResponse, HttpClientPortError> {
            self.seen.lock().unwrap().push(request.clone());
            let route = self
                .routes
                .get(&request.url)
                .unwrap_or_else(|| panic!("no route {}", request.url));
            let (status, status_text, headers, body) = route.clone()?;
            Ok(HttpClientResponse {
                url: request.url.clone(),
                status,
                status_text: status_text.to_string(),
                headers: headers
                    .iter()
                    .map(|(name, value)| (name.to_string(), value.to_string()))
                    .collect(),
                body: body.as_bytes().to_vec(),
                bytes: body.len() as i64,
                duration_ms: 5,
                egress: None,
            })
        }
    }

    struct Model(Mutex<Vec<String>>);

    impl ToolModelPort for Model {
        fn max_output_tokens(&self) -> i64 {
            3000
        }
        fn generate_text(
            &self,
            messages: &[ModelInputMessage],
            _max_output_tokens: i64,
            _cancel: &CancelToken,
        ) -> Result<String, String> {
            if let ModelMessageContent::Text(text) = &messages[0].content {
                self.0.lock().unwrap().push(text.clone());
            }
            Ok("Model answer.".to_string())
        }
    }

    struct Run {
        output: Result<Value, ToolError>,
        requests: Vec<HttpClientRequest>,
        events: Vec<Value>,
        prompts: Vec<String>,
    }

    fn run(input: Value, routes: Vec<(&str, Route)>) -> Run {
        let port = Arc::new(Port {
            routes: routes
                .into_iter()
                .map(|(url, route)| (url.to_string(), route))
                .collect(),
            seen: Mutex::new(Vec::new()),
        });
        let model = Arc::new(Model(Mutex::new(Vec::new())));
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut context =
            ToolExecutionContext::new("call_1", "sess_1", "/w", "/w", CancelToken::new());
        context.http_client_port = Some(port.clone());
        context.model = Some(model.clone());
        let sink = events.clone();
        context.emit_event = Some(Arc::new(move |event: SessionEvent| {
            let mut payload = event.payload.as_object().unwrap().clone();
            for key in ["requestId", "startedAt", "completedAt", "durationMs"] {
                payload.remove(key);
            }
            sink.lock().unwrap().push(Value::Object(payload));
        }));
        clear_web_fetch_cache_for_tests();
        // The duration varies: it is left out, the other keys keep their order.
        let output = web_fetch_handler(&input, &context).map(|output| {
            Value::Object(
                output
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(key, _)| *key != "durationMs")
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            )
        });
        let requests = port.seen.lock().unwrap().clone();
        let events = events.lock().unwrap().clone();
        let prompts = model.0.lock().unwrap().clone();
        Run {
            output,
            requests,
            events,
            prompts,
        }
    }

    fn ok(
        status: i64,
        text: &'static str,
        headers: Vec<(&'static str, &'static str)>,
        body: &'static str,
    ) -> Route {
        Ok((status, text, headers, body))
    }

    const HELP: &str = "\n\nThe response body was not retrieved. If this URL requires authentication, use an authenticated tool (e.g. `gh` for GitHub, or an MCP-provided fetch tool) instead of WebFetch.";

    /// The outputs, requests, events and model texts the original printed over the same
    /// scripted port (lanes/t3/webfetch_probe.ts, `handler` lines).
    #[test]
    fn the_handler_answers_as_the_original() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let html = run(
            json!({"url": "http://example.com/page", "prompt": "What?"}),
            vec![(
                "https://example.com/page",
                ok(
                    200,
                    "OK",
                    vec![("content-type", "text/html")],
                    "<h1>Hi</h1><p>Body</p>",
                ),
            )],
        );
        let output = html.output.unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&output),
            r#"{"url":"http://example.com/page","finalUrl":"https://example.com/page","status":200,"statusText":"OK","contentType":"text/html","bytes":22,"result":"Model answer.","cacheHit":false,"redirects":[],"truncated":false}"#
        );
        assert_eq!(format_web_fetch_model_content(&output), "Model answer.");
        let request = &html.requests[0];
        assert_eq!(request.url, "https://example.com/page");
        assert_eq!(
            request.headers.as_deref().unwrap(),
            [
                (
                    "User-Agent".to_string(),
                    "ZCode-WebFetch/0.1 (+https://zcode.ai; coding-agent-cli)".to_string()
                ),
                (
                    "Accept".to_string(),
                    "text/markdown, text/html, */*".to_string()
                )
            ]
        );
        assert_eq!(
            (request.timeout_ms, request.max_response_bytes),
            (Some(60_000), Some(10_485_760))
        );
        assert_eq!(
            html.events,
            [
                json!({"method": "GET", "source": "http_client", "status": "pending", "toolCallId": "call_1", "toolName": "WebFetch", "url": "https://example.com/page"}),
                json!({"method": "GET", "source": "http_client", "status": "complete", "statusCode": 200, "toolCallId": "call_1", "toolName": "WebFetch", "url": "https://example.com/page"})
            ]
        );
        assert!(
            html.prompts[0].starts_with("\nWeb page content:\n---\n# Hi\nBody\n---\n\nWhat?\n\n")
        );

        let not_found = run(
            json!({"url": "https://example.com/missing", "prompt": "x"}),
            vec![(
                "https://example.com/missing",
                ok(404, "", vec![("retry-after", "120")], ""),
            )],
        );
        assert_eq!(
            format_web_fetch_model_content(&not_found.output.unwrap()),
            format!("The server returned HTTP 404 Not Found.\nRetry-After: 120{HELP}")
        );
        let busy = run(
            json!({"url": "https://example.com/busy", "prompt": "x"}),
            vec![(
                "https://example.com/busy",
                ok(503, "", vec![("retry-after", "Wed, 21 Oct")], ""),
            )],
        );
        assert_eq!(
            format_web_fetch_model_content(&busy.output.unwrap()),
            format!("The server returned HTTP 503 Service Unavailable.{HELP}")
        );
        let odd = run(
            json!({"url": "https://example.com/odd", "prompt": "x"}),
            vec![("https://example.com/odd", ok(999, "", vec![], ""))],
        );
        assert_eq!(odd.output.unwrap()["statusText"], json!("Unknown Status"));
        let cross = run(
            json!({"url": "https://example.com/r", "prompt": "Find it"}),
            vec![(
                "https://example.com/r",
                ok(
                    301,
                    "Moved Permanently",
                    vec![("location", "https://other.com/target")],
                    "",
                ),
            )],
        );
        assert_eq!(
            zc_json::stringify::to_string(&cross.output.unwrap()),
            r#"{"url":"https://example.com/r","finalUrl":"https://example.com/r","status":301,"statusText":"Moved Permanently","contentType":"text/plain","bytes":342,"result":"REDIRECT DETECTED: The URL redirects to a different host.\n\nOriginal URL: https://example.com/r\nRedirect URL: https://other.com/target\nStatus: 301 Moved Permanently\n\nTo complete your request, I need to fetch content from the redirected URL. Please use WebFetch again with these parameters:\n- url: \"https://other.com/target\"\n- prompt: \"Find it\"","cacheHit":false,"redirects":[{"from":"https://example.com/r","to":"https://other.com/target","status":301}],"truncated":false}"#
        );
        let same = run(
            json!({"url": "https://example.com/r", "prompt": "x"}),
            vec![
                (
                    "https://example.com/r",
                    ok(302, "", vec![("Location", "/final")], ""),
                ),
                (
                    "https://example.com/final",
                    ok(200, "", vec![("content-type", "text/plain")], "Final text"),
                ),
            ],
        );
        let output = same.output.unwrap();
        assert_eq!(output["finalUrl"], json!("https://example.com/final"));
        assert_eq!(output["statusText"], json!("OK"));
        assert_eq!(
            output["redirects"],
            json!([{"from": "https://example.com/r", "to": "https://example.com/final", "status": 302}])
        );
        assert_eq!(same.events.len(), 4);
        let no_location = run(
            json!({"url": "https://example.com/r", "prompt": "x"}),
            vec![("https://example.com/r", ok(307, "", vec![], ""))],
        );
        assert_eq!(
            format_web_fetch_model_content(&no_location.output.unwrap()),
            format!("The server returned HTTP 307 Temporary Redirect.{HELP}")
        );
    }

    #[test]
    fn the_handler_fails_as_the_original() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let failure = |run: Run| {
            let error = run.output.unwrap_err();
            (
                error.message.clone(),
                web_fetch_error_code(&error).map(str::to_string),
            )
        };
        let pages: Vec<String> = (0..=11)
            .map(|index| format!("https://example.com/l{index}"))
            .collect();
        let locations: Vec<&'static str> = (1..=12)
            .map(|index| &*Box::leak(format!("/l{index}").into_boxed_str()))
            .collect();
        let routes = pages
            .iter()
            .zip(locations)
            .map(|(page, location)| (page.as_str(), ok(302, "", vec![("location", location)], "")))
            .collect();
        let looped = run(
            json!({"url": "https://example.com/l0", "prompt": "x"}),
            routes,
        );
        assert_eq!(looped.requests.len(), 11);
        assert_eq!(
            failure(looped),
            (
                "WebFetch exceeded the safe redirect limit".to_string(),
                Some("webfetch_too_many_redirects".to_string())
            )
        );
        assert_eq!(
            failure(run(
                json!({"url": "https://example.com/img", "prompt": "x"}),
                vec![(
                    "https://example.com/img",
                    ok(200, "", vec![("content-type", "image/png")], "PNG")
                )]
            )),
            (
                "Unsupported WebFetch content type: image/png".to_string(),
                Some("webfetch_fetch_failed".to_string())
            )
        );
        assert_eq!(
            failure(run(
                json!({"url": "https://example.com/p", "prompt": "x"}),
                vec![("https://example.com/p", ok(403, "", vec![("x-proxy-error", "blocked-by-allowlist")], ""))]
            )),
            (
                r#"{"error_type":"EGRESS_BLOCKED","domain":"example.com","message":"Access to example.com is blocked by the network egress proxy."}"#.to_string(),
                Some("webfetch_egress_blocked".to_string())
            )
        );
        let port_error = |code, message: &str| {
            Err(create_http_client_error(HttpClientErrorDetails {
                code,
                url: Some("https://example.com/x".to_string()),
                status: None,
                message: message.to_string(),
                cause: None,
            }))
        };
        let too_large = run(
            json!({"url": "https://example.com/x", "prompt": "x"}),
            vec![(
                "https://example.com/x",
                port_error(
                    HttpClientErrorCode::TooLarge,
                    "HTTP response is too large: bytes>10485760",
                ),
            )],
        );
        assert_eq!(
            too_large.events[1]["error"],
            json!("HTTP response is too large: bytes>10485760 (too_large)")
        );
        assert_eq!(
            failure(too_large),
            (
                "HTTP response is too large: bytes>10485760".to_string(),
                Some("webfetch_response_too_large".to_string())
            )
        );
        assert_eq!(
            failure(run(
                json!({"url": "https://example.com/x", "prompt": "x"}),
                vec![("https://example.com/x", port_error(HttpClientErrorCode::EgressBlocked, "HTTP public egress blocked example.com because it resolved to a non-public address 10.0.0.1"))]
            )),
            (
                "HTTP public egress blocked example.com because it resolved to a non-public address".to_string(),
                Some("webfetch_egress_blocked".to_string())
            )
        );
        let mut missing = ToolExecutionContext::new("call_1", "s", "/w", "/w", CancelToken::new());
        missing.model = None;
        assert_eq!(
            web_fetch_handler(
                &json!({"url": "https://example.com/x", "prompt": "x"}),
                &missing
            )
            .unwrap_err()
            .message,
            "HttpClientPort is not configured for WebFetch tool"
        );
        let local = run(json!({"url": "https://localhost/x", "prompt": "x"}), vec![]);
        assert!(local.requests.is_empty());
        assert_eq!(failure(local).0, "WebFetch requires a public hostname");
        let private = run(
            json!({"url": "https://192.168.1.1/x", "prompt": "x"}),
            vec![],
        );
        assert!(private.events.is_empty());
        assert_eq!(
            failure(private).0,
            "WebFetch cannot access private or local IP addresses"
        );
    }

    #[test]
    fn preapproved_markdown_the_cache_and_the_model_content() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let docs = run(
            json!({"url": "https://docs.python.org/3/x", "prompt": "x"}),
            vec![(
                "https://docs.python.org/3/x",
                ok(
                    200,
                    "",
                    vec![("content-type", "text/markdown")],
                    "# Python\nDocs",
                ),
            )],
        );
        assert!(docs.prompts.is_empty());
        assert_eq!(docs.output.unwrap()["result"], json!("# Python\nDocs"));
        // The second call of a URL is answered from the cache, without a request.
        clear_web_fetch_cache_for_tests();
        let port = Arc::new(Port {
            routes: [(
                "https://example.com/c".to_string(),
                ok(200, "", vec![("content-type", "text/plain")], "Cached body"),
            )]
            .into_iter()
            .collect(),
            seen: Mutex::new(Vec::new()),
        });
        let mut context = ToolExecutionContext::new("call_1", "s", "/w", "/w", CancelToken::new());
        context.http_client_port = Some(port.clone());
        context.model = Some(Arc::new(Model(Mutex::new(Vec::new()))));
        let input = json!({"url": "https://example.com/c", "prompt": "a"});
        let first = web_fetch_handler(&input, &context).unwrap();
        let second = web_fetch_handler(&input, &context).unwrap();
        assert_eq!(
            (first["cacheHit"].clone(), second["cacheHit"].clone()),
            (json!(false), json!(true))
        );
        assert_eq!(port.seen.lock().unwrap().len(), 1);
        clear_web_fetch_cache_for_tests();
        assert_eq!(
            [
                format_web_fetch_model_content(&json!({"result": "r", "finalUrl": "u"})),
                format_web_fetch_model_content(&json!("plain")),
                format_web_fetch_model_content(&json!({"result": "r"})),
            ],
            ["r", "plain", r#"{"result":"r"}"#]
        );
    }
}
