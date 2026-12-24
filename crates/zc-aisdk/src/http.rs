//! JSON calls to provider APIs: `postJsonToApi` / `postToApi` and the response handlers of
//! `@ai-sdk/provider-utils` 4.0.39 (the copy the OpenAI-compatible provider resolves), the header
//! helpers (`combineHeaders`, `normalizeHeaders`, `withUserAgentSuffix`,
//! `extractResponseHeaders`), JSON parsing with schema validation (`parseJSON`,
//! `safeParseJSON`, `TypeValidationError`) and the server-sent event stream of parsed JSON
//! chunks (`parseJsonEventStream`) as a blocking pull iterator.
//!
//! Deviation: the SDK's own user agent is not sent (see [`with_user_agent_suffix`]). The original
//! sends three parts behind a user agent the caller gives, or alone:
//! 1. the package: `ai-sdk/<openai-compatible|openai|anthropic>/<version>` from the provider's
//!    header function, or `ai/6.0.193` in its place from `generateText`;
//! 2. `ai-sdk/provider-utils/<version>` from `postToApi`;
//! 3. the runtime, `runtime/node.js/26` in production, from `navigator.userAgent` of Node 21+
//!    ([`DEFAULT_RUNTIME_USER_AGENT`]).
//!
//! The parts stay parameters of the ported functions.

use std::collections::VecDeque;

use serde_json::Value;
use zc_net::sse::SseParser;
use zc_rt::CancelToken;
use zc_schema::schema::Schema;

use crate::error::{AiError, ApiCallError};
use crate::fetch::{FetchFailed, FetchRequest, FetchResponse, ResponseBody, SharedFetch};
use crate::types::HeaderList;
use crate::util::secure_json_parse;

/// The `@ai-sdk/provider-utils` copy that `@ai-sdk/openai-compatible` 2.0.60 resolves (its own
/// nested one): its behaviour is ported here and its version goes into the user agent.
pub const PROVIDER_UTILS_VERSION: &str = "4.0.39";

/// The top-level `@ai-sdk/provider-utils` that `@ai-sdk/anthropic` 3.0.81 and `@ai-sdk/openai`
/// 3.0.65 resolve (the user agent suffix of those providers).
pub const PROVIDER_UTILS_VERSION_TOP_LEVEL: &str = "4.0.27";

/// `getRuntimeEnvironmentUserAgent()` of the production runtime (Node 26).
pub const DEFAULT_RUNTIME_USER_AGENT: &str = "runtime/node.js/26";

/// `DEFAULT_MAX_DOWNLOAD_SIZE` of `readResponseWithSizeLimit` (2 GiB).
pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024 * 1024;

/// `combineHeaders(...headers)`: object spread of header records. Names keep their spelling; a
/// later entry with the same exact name replaces the value in place.
pub fn combine_headers(lists: &[Option<&HeaderList>]) -> HeaderList {
    let mut out: HeaderList = Vec::new();
    for list in lists.iter().flatten() {
        for (name, value) in list.iter() {
            match out.iter_mut().find(|(key, _)| key == name) {
                Some((_, slot)) => *slot = value.clone(),
                None => out.push((name.clone(), value.clone())),
            }
        }
    }
    out
}

/// `normalizeHeaders`: lowercase names, `undefined` values dropped, later names win in place.
pub fn normalize_headers(list: &HeaderList) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, value) in list {
        let Some(value) = value else { continue };
        let lower = name.to_ascii_lowercase();
        match out.iter_mut().find(|(key, _)| *key == lower) {
            Some((_, slot)) => *slot = value.clone(),
            None => out.push((lower, value.clone())),
        }
    }
    out
}

fn trim_header_value(value: &str) -> String {
    value
        .trim_matches(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
        .to_string()
}

/// `withUserAgentSuffix(headers, ...parts)`: the result of `Object.fromEntries(new
/// Headers(...).entries())`: lowercase names sorted, values trimmed.
///
/// Deviation (the coordinator's ruling: a model request carries nothing that identifies the
/// program): the SDK appends `parts` (`ai/6.0.193`, `ai-sdk/<package>/<version>`,
/// `runtime/node.js/26`) to `user-agent`, or makes the header from them. Here they are not sent:
/// a `user-agent` the user declared stays as it is written, and without one there is none.
pub fn with_user_agent_suffix(list: &HeaderList, _parts: &[&str]) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = normalize_headers(list)
        .into_iter()
        .map(|(name, value)| (name, trim_header_value(&value)))
        .collect();
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    headers
}

/// Converts a list of set headers into a [`HeaderList`].
pub fn header_list(pairs: &[(String, String)]) -> HeaderList {
    pairs
        .iter()
        .map(|(k, v)| (k.clone(), Some(v.clone())))
        .collect()
}

/// The outcome of `safeParseJSON`.
#[derive(Debug, Clone)]
pub enum ParseResult {
    /// Parsed (and validated, when a schema was given).
    Success {
        /// The validated value (the schema's output).
        value: Value,
        /// The value as parsed, before validation.
        raw_value: Value,
    },
    /// Parsing or validation failed.
    Failure {
        /// `JSONParseError` or `TypeValidationError`.
        error: AiError,
        /// The parsed value when only validation failed.
        raw_value: Option<Value>,
    },
}

/// `safeValidateTypes` with a zod schema: the schema's output or a `TypeValidationError`.
pub fn validate_types(value: &Value, schema: &Schema) -> Result<Value, AiError> {
    let result = schema.safe_parse(value);
    if result.success {
        return Ok(result.data.unwrap_or(Value::Null));
    }
    let cause = result.error.map(|e| e.message()).unwrap_or_default();
    Err(AiError::TypeValidation {
        value: value.clone(),
        cause,
    })
}

/// `safeParseJSON({ text, schema })`.
pub fn safe_parse_json(text: &str, schema: Option<&Schema>) -> ParseResult {
    let raw = match secure_json_parse(text) {
        Ok(value) => value,
        Err(error) => {
            return ParseResult::Failure {
                error: AiError::JsonParse {
                    text: text.to_string(),
                    cause: error.0,
                },
                raw_value: None,
            };
        }
    };
    match schema {
        None => ParseResult::Success {
            value: raw.clone(),
            raw_value: raw,
        },
        Some(schema) => match validate_types(&raw, schema) {
            Ok(value) => ParseResult::Success {
                value,
                raw_value: raw,
            },
            Err(error) => ParseResult::Failure {
                error,
                raw_value: Some(raw),
            },
        },
    }
}

/// `parseJSON({ text, schema })`: the value or the error.
pub fn parse_json(text: &str, schema: Option<&Schema>) -> Result<Value, AiError> {
    match safe_parse_json(text, schema) {
        ParseResult::Success { value, .. } => Ok(value),
        ParseResult::Failure { error, .. } => Err(error),
    }
}

/// What a response handler receives.
pub struct HandlerInput {
    /// The response.
    pub response: FetchResponse,
    /// The URL that was called.
    pub url: String,
    /// The request body as JSON.
    pub request_body_values: Value,
}

fn read_text(response: &mut FetchResponse, cancel: &CancelToken) -> Result<String, AiError> {
    let bytes = response.read_all(MAX_RESPONSE_BYTES, cancel)?;
    Ok(zc_net::fetch::decode_text(&bytes))
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// The error structure of a provider: its error schema and how to turn the parsed body into a
/// message (`ProviderErrorStructure`).
#[derive(Clone)]
pub struct ErrorStructure {
    /// The zod schema of the error body.
    pub error_schema: Schema,
    /// The message of a parsed error body.
    pub error_to_message: fn(&Value) -> String,
}

/// `createJsonErrorResponseHandler`: the `APICallError` of a non-2xx response.
pub fn json_error_response_handler(
    structure: &ErrorStructure,
    mut input: HandlerInput,
    cancel: &CancelToken,
) -> Result<ApiCallError, AiError> {
    let body = read_text(&mut input.response, cancel)?;
    let headers = input.response.header_record();
    let status = input.response.status;
    let mut error = ApiCallError::new(
        input.response.status_text.clone(),
        input.url,
        input.request_body_values,
    );
    error.status_code = Some(status);
    error.response_headers = Some(headers);
    error.is_retryable = ApiCallError::default_retryable(Some(status));
    if js_trim(&body).is_empty() {
        error.response_body = Some(body);
        return Ok(error);
    }
    if let Ok(parsed) = parse_json(&body, Some(&structure.error_schema)) {
        error.message = (structure.error_to_message)(&parsed);
        error.data = Some(parsed);
    }
    error.response_body = Some(body);
    Ok(error)
}

/// The successful result of [`json_response_handler`].
#[derive(Debug, Clone)]
pub struct JsonResponse {
    /// The response headers.
    pub headers: Vec<(String, String)>,
    /// The validated body.
    pub value: Value,
    /// The body as parsed.
    pub raw_value: Value,
}

/// `createJsonResponseHandler(schema)`.
pub fn json_response_handler(
    schema: &Schema,
    mut input: HandlerInput,
    cancel: &CancelToken,
) -> Result<JsonResponse, AiError> {
    let body = read_text(&mut input.response, cancel)?;
    let headers = input.response.header_record();
    match safe_parse_json(&body, Some(schema)) {
        ParseResult::Success { value, raw_value } => Ok(JsonResponse {
            headers,
            value,
            raw_value,
        }),
        ParseResult::Failure { error, .. } => {
            let status = input.response.status;
            let mut api = ApiCallError::new(
                "Invalid JSON response",
                input.url,
                input.request_body_values,
            );
            api.cause = Some(Box::new(error));
            api.status_code = Some(status);
            api.response_headers = Some(headers);
            api.response_body = Some(body);
            api.is_retryable = ApiCallError::default_retryable(Some(status));
            Err(api.into_error())
        }
    }
}

/// `parseJsonEventStream`: the body decoded as server-sent events, each `data` parsed as JSON
/// and validated (`[DONE]` is skipped), pulled one at a time.
pub struct JsonEventStream {
    body: Box<dyn ResponseBody>,
    parser: SseParser,
    pending: VecDeque<String>,
    schema: Schema,
    finished: bool,
    buf: Vec<u8>,
}

impl JsonEventStream {
    /// A stream over `body` validating each chunk with `schema`.
    pub fn new(body: Box<dyn ResponseBody>, schema: Schema) -> JsonEventStream {
        JsonEventStream {
            body,
            parser: SseParser::new(),
            pending: VecDeque::new(),
            schema,
            finished: false,
            buf: vec![0u8; 16 * 1024],
        }
    }

    /// The next parsed chunk; `Ok(None)` at the end of the body.
    pub fn next(&mut self, cancel: &CancelToken) -> Result<Option<ParseResult>, AiError> {
        loop {
            while let Some(data) = self.pending.pop_front() {
                if data == "[DONE]" {
                    continue;
                }
                return Ok(Some(safe_parse_json(&data, Some(&self.schema))));
            }
            if self.finished {
                return Ok(None);
            }
            let count = self.body.read(&mut self.buf, cancel)?;
            let events = if count == 0 {
                self.finished = true;
                self.parser.finish()
            } else {
                self.parser.feed(&self.buf[..count])
            };
            self.pending
                .extend(events.into_iter().map(|event| event.data));
        }
    }
}

/// `postJsonToApi` arguments.
pub struct PostJson<'a> {
    /// The URL.
    pub url: String,
    /// The headers (before `Content-Type` and the user agent are added).
    pub headers: HeaderList,
    /// The body.
    pub body: &'a Value,
    /// The `fetch` to call.
    pub fetch: &'a SharedFetch,
    /// The runtime part of the user agent.
    pub runtime_user_agent: &'a str,
    /// The `@ai-sdk/provider-utils` version of the user agent suffix
    /// ([`PROVIDER_UTILS_VERSION`] or [`PROVIDER_UTILS_VERSION_TOP_LEVEL`]).
    pub provider_utils_version: &'a str,
}

/// `postJsonToApi` / `postToApi`: sends the body as JSON text, hands a non-2xx response to
/// `failed` (whose `APICallError` is returned as the error) and a 2xx response to `success`.
/// Errors keep the SDK's wrapping: an abort passes through, a network failure becomes a
/// retryable `APICallError` (`Cannot connect to API: ...`), handler failures that are not
/// `APICallError`s become `Failed to process error response` / `Failed to process successful
/// response`.
pub fn post_json_to_api<T>(
    args: PostJson<'_>,
    failed: impl FnOnce(HandlerInput, &CancelToken) -> Result<ApiCallError, AiError>,
    success: impl FnOnce(HandlerInput, &CancelToken) -> Result<T, AiError>,
    cancel: &CancelToken,
) -> Result<T, AiError> {
    let mut headers: HeaderList = vec![("Content-Type".into(), Some("application/json".into()))];
    headers = combine_headers(&[Some(&headers), Some(&args.headers)]);
    let suffix = format!("ai-sdk/provider-utils/{}", args.provider_utils_version);
    let sent = with_user_agent_suffix(&headers, &[&suffix, args.runtime_user_agent]);
    let content = zc_json::stringify::to_string(args.body);
    let request = FetchRequest {
        url: args.url.clone(),
        method: "POST".into(),
        headers: sent,
        body: Some(content),
    };
    let values = args.body.clone();
    let outcome = (|| {
        let response = args.fetch.fetch(request, cancel)?;
        let response_headers = response.header_record();
        let status = response.status;
        let input = HandlerInput {
            response,
            url: args.url.clone(),
            request_body_values: values.clone(),
        };
        if !(200..300).contains(&status) {
            return match failed(input, cancel) {
                Ok(error) => Err(error.into_error()),
                Err(error) if error.is_abort() || matches!(error, AiError::ApiCall(_)) => {
                    Err(error)
                }
                Err(error) => {
                    let mut api = ApiCallError::new(
                        "Failed to process error response",
                        args.url.clone(),
                        values.clone(),
                    );
                    api.cause = Some(Box::new(error));
                    api.status_code = Some(status);
                    api.response_headers = Some(response_headers);
                    api.is_retryable = ApiCallError::default_retryable(Some(status));
                    Err(api.into_error())
                }
            };
        }
        match success(input, cancel) {
            Ok(value) => Ok(value),
            Err(error) if error.is_abort() || matches!(error, AiError::ApiCall(_)) => Err(error),
            Err(error) => {
                let mut api = ApiCallError::new(
                    "Failed to process successful response",
                    args.url.clone(),
                    values.clone(),
                );
                api.cause = Some(Box::new(error));
                api.status_code = Some(status);
                api.response_headers = Some(response_headers);
                api.is_retryable = ApiCallError::default_retryable(Some(status));
                Err(api.into_error())
            }
        }
    })();
    outcome.map_err(|error| handle_fetch_error(error, &args.url, &values))
}

/// `handleFetchError`: a network failure of `fetch` becomes a retryable `APICallError`.
pub fn handle_fetch_error(error: AiError, url: &str, request_body_values: &Value) -> AiError {
    if let Some(failed) = error.downcast_custom::<FetchFailed>() {
        let mut api = ApiCallError::new(
            format!("Cannot connect to API: {}", failed.cause),
            url,
            request_body_values.clone(),
        );
        api.is_retryable = true;
        api.cause = Some(Box::new(AiError::Message(failed.cause.clone())));
        return api.into_error();
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::{Canned, CannedFetch};
    use serde_json::json;
    use std::sync::Arc;

    fn h(pairs: &[(&str, Option<&str>)]) -> HeaderList {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.map(str::to_string)))
            .collect()
    }

    #[test]
    fn headers_are_sorted_and_lowercased_and_no_sdk_names_itself() {
        // The SDK gives `ai-sdk/provider-utils/4.0.39 runtime/node.js/26` here.
        assert_eq!(
            with_user_agent_suffix(
                &h(&[("X-A", Some(" 1 "))]),
                &["ai-sdk/provider-utils/4.0.39", "runtime/node.js/26"],
            ),
            vec![("x-a".to_string(), "1".to_string())]
        );
        let headers = combine_headers(&[
            Some(&h(&[
                ("Authorization", Some("Bearer k")),
                ("user-agent", Some("of-the-provider/1")),
            ])),
            Some(&h(&[
                ("User-Agent", Some("of-the-user/2")),
                ("X-Null", None),
            ])),
        ]);
        let sent = with_user_agent_suffix(
            &headers,
            &["ai-sdk/provider-utils/4.0.39", "runtime/node.js/26"],
        );
        assert_eq!(
            sent,
            vec![
                ("authorization".to_string(), "Bearer k".to_string()),
                ("user-agent".to_string(), "of-the-user/2".to_string()),
            ]
        );
    }

    #[test]
    fn network_failures_become_retryable_api_call_errors() {
        let fetch: SharedFetch = CannedFetch::new(vec![Canned::NetworkFailure {
            cause: "connect ECONNREFUSED".into(),
        }]);
        let body = json!({"a": 1});
        let result: Result<(), AiError> = post_json_to_api(
            PostJson {
                url: "http://x/".into(),
                headers: Vec::new(),
                body: &body,
                fetch: &fetch,
                runtime_user_agent: "r",
                provider_utils_version: PROVIDER_UTILS_VERSION,
            },
            |_, _| Ok(ApiCallError::new("unused", "", Value::Null)),
            |_, _| Ok(()),
            &CancelToken::new(),
        );
        match result {
            Err(AiError::ApiCall(error)) => {
                assert_eq!(error.message, "Cannot connect to API: connect ECONNREFUSED");
                assert!(error.is_retryable);
                assert_eq!(error.request_body_values, body);
            }
            other => panic!("expected an APICallError, got {other:?}"),
        }
    }

    #[test]
    fn event_stream_skips_done_and_reports_bad_chunks() {
        let body = "data: {\"a\":1}\n\ndata: {bad}\n\ndata: [DONE]\n\n";
        let fetch: Arc<CannedFetch> = CannedFetch::new(vec![Canned::ok(&[], body)]);
        let response = crate::fetch::Fetch::fetch(
            fetch.as_ref(),
            FetchRequest {
                url: "u".into(),
                method: "POST".into(),
                headers: vec![],
                body: None,
            },
            &CancelToken::new(),
        )
        .expect("canned");
        let mut stream = JsonEventStream::new(response.body, zc_schema::schema::unknown());
        let cancel = CancelToken::new();
        assert!(matches!(
            stream.next(&cancel),
            Ok(Some(ParseResult::Success { .. }))
        ));
        match stream.next(&cancel) {
            Ok(Some(ParseResult::Failure {
                error: AiError::JsonParse { text, .. },
                ..
            })) => assert_eq!(text, "{bad}"),
            other => panic!("expected a parse failure, got {other:?}"),
        }
        assert!(matches!(stream.next(&cancel), Ok(None)));
    }

    #[test]
    fn read_body_limit() {
        let mut body = crate::fetch::BytesBody::new(vec![1, 2, 3]);
        assert!(crate::fetch::read_body_to_end(&mut body, 2, &CancelToken::new()).is_err());
    }
}
