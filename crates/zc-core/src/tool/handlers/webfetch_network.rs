//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-network.ts`: the requests of a
//! WebFetch call through the context's HTTP client port: the literal egress guard before each
//! GET, redirects followed by hand on the same host (up to ten), a redirect to another host or a
//! non-success status returned as such, the egress proxy's block refused, the body extracted.
//!
//! Differences: the error text of a failed request is built from the error and its `source()`
//! chain as the TypeScript builds it from `cause` (the deepest message, the deepest `code`); the
//! codes known here are the `HttpClientPortError` codes (`network_error`, `timeout`, ...), the
//! port's transport errors carry none of node's system codes. The raw page is not stored (no
//! artifact store port, see `webfetch_content`).

use std::error::Error;
use std::sync::LazyLock;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::http_client_port::{
    HttpClientErrorCode, HttpClientMethod, HttpClientPortError, HttpClientRedirectPolicy,
    HttpClientRequest, HttpClientResponse, HttpClientRunOptions,
};
use zc_contracts::tools::webfetch::WebFetchRedirect;
use zc_net::url::Url;
use zc_regex::JsRegex;

use crate::tool::handlers::webfetch_constants::{
    DEFAULT_WEBFETCH_TIMEOUT_MS, MAX_REDIRECTS, MAX_WEBFETCH_RESPONSE_BYTES, WEBFETCH_TOOL_NAME,
    WEBFETCH_USER_AGENT,
};
use crate::tool::handlers::webfetch_content::extract_readable_content;
use crate::tool::handlers::webfetch_egress_guard::assert_web_fetch_literal_egress;
use crate::tool::handlers::webfetch_errors::{WebFetchErrorCode, fields, web_fetch_error};
use crate::tool::handlers::webfetch_trace::{
    emit_network_request_status, now_ms, trace_from_context,
};
use crate::tool::handlers::webfetch_types::{
    CachedFetchContent, FetchAndExtractContentResult, HttpErrorFetchContent, RedirectFetchContent,
};
use crate::tool::handlers::webfetch_url::{
    is_permitted_redirect, redact_url_credentials, resolve_redirect_url,
};
use crate::tool::types::{ToolError, ToolExecutionContext};

/// Fetches `url` (the normalized form of `original_url`) and extracts its text.
pub fn fetch_and_extract_content(
    context: &ToolExecutionContext,
    original_url: &str,
    url: Url,
) -> Result<FetchAndExtractContentResult, ToolError> {
    let Some(port) = &context.http_client_port else {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from(WEBFETCH_TOOL_NAME));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "HttpClientPort is not configured for WebFetch tool",
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let mut redirects: Vec<WebFetchRedirect> = Vec::new();
    let mut current_url = url;
    let mut response: Option<HttpClientResponse> = None;
    for _ in 0..=MAX_REDIRECTS {
        // WebFetch leaves the network from the agent's machine: before every real GET, a local
        // or private literal target is refused.
        assert_web_fetch_literal_egress(&current_url)?;
        let request_id = format!("net_{}", zc_libs::ids::uuid_v4());
        let started_at = now_ms();
        let started_iso = zc_json::date::to_iso(started_at);
        emit_network_request_status(
            context,
            status_payload(&[
                ("method", Value::from("GET")),
                ("requestId", Value::from(request_id.as_str())),
                ("source", Value::from("http_client")),
                ("startedAt", Value::from(started_iso.as_str())),
                ("status", Value::from("pending")),
                ("toolCallId", Value::from(context.tool_call_id.as_str())),
                ("toolName", Value::from(WEBFETCH_TOOL_NAME)),
                ("url", Value::from(current_url.href())),
            ]),
        );
        let request = HttpClientRequest {
            url: current_url.href(),
            method: Some(HttpClientMethod::Get),
            headers: Some(web_fetch_headers()),
            body: None,
            timeout_ms: Some(DEFAULT_WEBFETCH_TIMEOUT_MS),
            max_response_bytes: Some(MAX_WEBFETCH_RESPONSE_BYTES),
            redirect: Some(HttpClientRedirectPolicy::Manual),
            egress_policy: None,
            trace: Some(trace_from_context(context)),
        };
        match port.request(&request, &HttpClientRunOptions::default(), &context.cancel) {
            Ok(answer) => {
                let mut payload = vec![
                    ("completedAt", Value::from(zc_json::date::to_iso(now_ms()))),
                    ("durationMs", Value::from(answer.duration_ms)),
                ];
                if let Some(egress) = &answer.egress {
                    payload.push((
                        "egress",
                        serde_json::to_value(egress).unwrap_or(Value::Null),
                    ));
                }
                payload.extend([
                    ("method", Value::from("GET")),
                    ("requestId", Value::from(request_id.as_str())),
                    ("source", Value::from("http_client")),
                    ("startedAt", Value::from(started_iso.as_str())),
                    ("status", Value::from("complete")),
                    ("statusCode", Value::from(answer.status)),
                    ("toolCallId", Value::from(context.tool_call_id.as_str())),
                    ("toolName", Value::from(WEBFETCH_TOOL_NAME)),
                    ("url", Value::from(answer.url.as_str())),
                ]);
                emit_network_request_status(context, status_payload(&payload));
                response = Some(answer);
            }
            Err(error) => {
                let error_message = format_web_fetch_request_error(&error, &current_url);
                let mut payload = vec![
                    ("completedAt", Value::from(zc_json::date::to_iso(now_ms()))),
                    ("durationMs", Value::from((now_ms() - started_at).max(0))),
                    ("error", Value::from(error_message.as_str())),
                    ("method", Value::from("GET")),
                    ("requestId", Value::from(request_id.as_str())),
                    ("source", Value::from("http_client")),
                    ("startedAt", Value::from(started_iso.as_str())),
                    ("status", Value::from("error")),
                ];
                if let Some(status) = error.status {
                    payload.push(("statusCode", Value::from(status)));
                }
                payload.extend([
                    ("toolCallId", Value::from(context.tool_call_id.as_str())),
                    ("toolName", Value::from(WEBFETCH_TOOL_NAME)),
                    ("url", Value::from(current_url.href())),
                ]);
                emit_network_request_status(context, status_payload(&payload));
                return Err(request_failure(error, error_message, &current_url));
            }
        }
        let Some(answer) = &response else {
            break;
        };
        // The network layer settles by response class: redirects and HTTP errors never reach
        // the extraction and the model.
        if !is_redirect_status(answer.status) {
            break;
        }
        match classify_redirect(answer, &current_url, &mut redirects, original_url)? {
            Classified::Terminal(result) => return Ok(result),
            Classified::Next(next) => current_url = next,
        }
    }
    let Some(response) = response else {
        return Err(web_fetch_error(
            WebFetchErrorCode::FetchFailed,
            "WebFetch did not receive a response",
            fields(&[("url", Value::from(original_url))]),
            None,
        ));
    };
    if is_redirect_status(response.status) {
        return Err(web_fetch_error(
            WebFetchErrorCode::TooManyRedirects,
            "WebFetch exceeded the safe redirect limit",
            fields(&[
                ("maxRedirects", Value::from(MAX_REDIRECTS)),
                ("url", Value::from(current_url.href())),
            ]),
            None,
        ));
    }
    throw_if_proxy_blocked(&response, &current_url)?;
    if !is_successful_status(response.status) {
        return Ok(FetchAndExtractContentResult::HttpError(
            to_http_error_fetch_content(&response, &current_url, &redirects, original_url),
        ));
    }
    let content_type = read_header(&response.headers, "content-type").unwrap_or_default();
    let content = extract_readable_content(&response.body, &content_type)?;
    Ok(FetchAndExtractContentResult::Content(CachedFetchContent {
        artifact_path: None,
        artifact_uri: None,
        bytes: response.bytes,
        size_bytes: content.len(),
        content,
        content_type,
        final_url: current_url.href(),
        redirects,
        status: response.status,
        status_text: response.status_text,
    }))
}

enum Classified {
    Terminal(FetchAndExtractContentResult),
    Next(Url),
}

fn classify_redirect(
    response: &HttpClientResponse,
    current_url: &Url,
    redirects: &mut Vec<WebFetchRedirect>,
    original_url: &str,
) -> Result<Classified, ToolError> {
    let location = read_header(&response.headers, "location").filter(|location| {
        !location
            .trim_matches(zc_json::number::is_js_whitespace)
            .is_empty()
    });
    let Some(location) = location else {
        return Ok(Classified::Terminal(
            FetchAndExtractContentResult::HttpError(to_http_error_fetch_content(
                response,
                current_url,
                redirects,
                original_url,
            )),
        ));
    };
    let next_url = resolve_redirect_url(&location, current_url)?;
    let display_next_url = redact_url_credentials(&next_url);
    let redirect = WebFetchRedirect {
        from: current_url.href(),
        to: display_next_url.clone(),
        status: response.status,
    };
    if !is_permitted_redirect(current_url, &next_url) {
        let mut all = redirects.clone();
        all.push(redirect);
        return Ok(Classified::Terminal(
            FetchAndExtractContentResult::Redirect(RedirectFetchContent {
                original_url: current_url.href(),
                redirect_url: display_next_url,
                redirects: all,
                status: response.status,
                status_text: response.status_text.clone(),
            }),
        ));
    }
    redirects.push(redirect);
    Ok(Classified::Next(next_url))
}

fn to_http_error_fetch_content(
    response: &HttpClientResponse,
    current_url: &Url,
    redirects: &[WebFetchRedirect],
    original_url: &str,
) -> HttpErrorFetchContent {
    let retry_after = read_header(&response.headers, "retry-after").filter(|value| {
        (1..=6).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
    });
    HttpErrorFetchContent {
        final_url: current_url.href(),
        original_url: original_url.to_string(),
        redirects: redirects.to_vec(),
        retry_after,
        status: response.status,
        status_text: response.status_text.clone(),
    }
}

fn throw_if_proxy_blocked(
    response: &HttpClientResponse,
    current_url: &Url,
) -> Result<(), ToolError> {
    if read_header(&response.headers, "x-proxy-error").as_deref() != Some("blocked-by-allowlist") {
        return Ok(());
    }
    let domain = current_url.hostname().to_string();
    let mut body = Map::new();
    body.insert("error_type".to_string(), Value::from("EGRESS_BLOCKED"));
    body.insert("domain".to_string(), Value::from(domain.as_str()));
    body.insert(
        "message".to_string(),
        Value::from(format!(
            "Access to {domain} is blocked by the network egress proxy."
        )),
    );
    Err(web_fetch_error(
        WebFetchErrorCode::EgressBlocked,
        &zc_json::stringify::to_string(&Value::Object(body)),
        fields(&[
            ("domain", Value::from(domain.as_str())),
            ("error_type", Value::from("EGRESS_BLOCKED")),
            ("url", Value::from(current_url.href())),
        ]),
        None,
    ))
}

/// The failure of a request as the error the handler throws.
fn request_failure(error: HttpClientPortError, message: String, current_url: &Url) -> ToolError {
    let cause: std::sync::Arc<dyn Error + Send + Sync> = std::sync::Arc::new(error.clone());
    match error.code {
        HttpClientErrorCode::TooLarge => web_fetch_error(
            WebFetchErrorCode::ResponseTooLarge,
            &error.message,
            fields(&[("url", error.url.as_deref().map_or(Value::Null, Value::from))]),
            Some(cause),
        ),
        HttpClientErrorCode::EgressBlocked => web_fetch_error(
            WebFetchErrorCode::EgressBlocked,
            &message,
            fields(&[
                ("domain", Value::from(current_url.hostname())),
                ("error_type", Value::from("EGRESS_BLOCKED")),
                ("url", Value::from(current_url.href())),
            ]),
            Some(cause),
        ),
        _ => web_fetch_error(
            WebFetchErrorCode::FetchFailed,
            &message,
            fields(&[("url", Value::from(current_url.href()))]),
            Some(cause),
        ),
    }
}

/// Public egress may have seen the blocked name's address; that address must not reach the
/// model.
fn format_egress_blocked_message(message: &str, domain: &str) -> String {
    if message.contains("resolved to") {
        return format!(
            "HTTP public egress blocked {domain} because it resolved to a non-public address"
        );
    }
    message.to_string()
}

fn format_web_fetch_request_error(error: &HttpClientPortError, current_url: &Url) -> String {
    if error.code == HttpClientErrorCode::EgressBlocked {
        return format_egress_blocked_message(&error.message, current_url.hostname());
    }
    format_request_error(error)
}

fn web_fetch_headers() -> Vec<(String, String)> {
    vec![
        ("User-Agent".to_string(), WEBFETCH_USER_AGENT.to_string()),
        (
            "Accept".to_string(),
            "text/markdown, text/html, */*".to_string(),
        ),
    ]
}

/// The error's text with the deepest cause and its code (`formatRequestError`).
fn format_request_error(error: &HttpClientPortError) -> String {
    let fallback = if error.message.is_empty() {
        "WebFetch request failed".to_string()
    } else {
        error.message.clone()
    };
    let (message, code) = deepest_cause_details(error);
    if let Some(compact) = message
        .as_deref()
        .and_then(compact_known_network_cause_message)
    {
        return compact;
    }
    let fallback_with_code = append_error_code(&fallback, code.as_deref());
    match message {
        Some(message) if message != fallback => {
            format!(
                "{fallback}: {}",
                append_error_code(&message, code.as_deref())
            )
        }
        _ => fallback_with_code,
    }
}

static CONNECT_TIMEOUT: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(
        r"^Connect Timeout Error \(attempted address: .+:(\d+), timeout: ([^)]+)\)$",
        "u",
    )
    .expect("the connect-timeout expression is valid")
});

fn compact_known_network_cause_message(message: &str) -> Option<String> {
    let captures = CONNECT_TIMEOUT.captures(message)?;
    let port = captures.get(1)?.as_str().to_string();
    let timeout = captures.get(2)?.as_str().to_string();
    Some(format!("Connect Timeout Error ({port}, timeout {timeout})"))
}

/// The deepest non-empty message of the error chain and the deepest code.
fn deepest_cause_details(error: &HttpClientPortError) -> (Option<String>, Option<String>) {
    let mut message = None;
    let mut code = None;
    let mut current: Option<&(dyn Error + 'static)> = Some(error);
    let mut depth = 0;
    while let Some(link) = current {
        depth += 1;
        if depth > 32 {
            break;
        }
        let text = link.to_string();
        let trimmed = text.trim_matches(zc_json::number::is_js_whitespace);
        if !trimmed.is_empty() {
            message = Some(trimmed.to_string());
        }
        if let Some(port_error) = link.downcast_ref::<HttpClientPortError>()
            && let Ok(Value::String(name)) = serde_json::to_value(port_error.code)
        {
            code = Some(name);
        }
        current = link.source();
    }
    (message, code)
}

fn append_error_code(message: &str, code: Option<&str>) -> String {
    match code {
        Some(code) if !code.is_empty() && !message.contains(code) => format!("{message} ({code})"),
        _ => message.to_string(),
    }
}

/// A header by name: the lower-case key first, then any case.
fn read_header(headers: &[(String, String)], name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    headers
        .iter()
        .find(|(key, _)| *key == lower)
        .or_else(|| headers.iter().find(|(key, _)| key.to_lowercase() == lower))
        .map(|(_, value)| value.clone())
}

fn is_redirect_status(status: i64) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn is_successful_status(status: i64) -> bool {
    (200..300).contains(&status)
}

fn status_payload(pairs: &[(&str, Value)]) -> Map<String, Value> {
    fields(pairs)
}
