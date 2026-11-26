//! Port of `apps/zcode-cli/packages/contracts/src/tools/webfetch.ts`: the WebFetch tool, URL
//! fetch and extraction.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `WebFetchErrorCode`
//! (an `as const` object of strings) is an enum that crosses JSON as the string; `startedAt:
//! Date` is epoch milliseconds; the tool call and result interfaces are plain structs (`name` is
//! always `"WebFetch"`).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

/// The input of WebFetch.
pub fn web_fetch_input_schema() -> Schema {
    object([
        (
            "url",
            string().url().describe("The URL to fetch content from"),
        ),
        (
            "prompt",
            string().describe("The prompt to run on the fetched content"),
        ),
    ])
}

/// The type inferred from [`web_fetch_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebFetchInput {
    /// The URL.
    pub url: String,
    /// The prompt to run on the content.
    pub prompt: String,
}

/// `WebFetchInputJsonSchema`.
pub fn web_fetch_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&web_fetch_input_schema())
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// One redirect that was followed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebFetchRedirect {
    /// The URL redirected from.
    pub from: String,
    /// The URL redirected to.
    pub to: String,
    /// The redirect status.
    pub status: i64,
}

/// The result of a WebFetch call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebFetchOutput {
    /// The requested URL.
    pub url: String,
    /// The URL after redirects.
    pub final_url: String,
    /// The HTTP status.
    pub status: i64,
    /// The HTTP status text.
    pub status_text: String,
    /// The content type.
    pub content_type: String,
    /// The body size.
    pub bytes: i64,
    /// How long the fetch took.
    pub duration_ms: i64,
    /// The extracted result.
    pub result: String,
    /// Whether the cache answered.
    pub cache_hit: bool,
    /// The redirects followed.
    pub redirects: Vec<WebFetchRedirect>,
    /// The URI of the stored artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_uri: Option<String>,
    /// The path of the stored artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
    /// Whether the result was cut.
    pub truncated: bool,
}

/// `WebFetchRedirectSchema`.
pub fn web_fetch_redirect_schema() -> Schema {
    object([
        ("from", string()),
        ("to", string()),
        ("status", number().int().nonnegative()),
    ])
    .strict()
}

/// `WebFetchOutputSchema`.
pub fn web_fetch_output_schema() -> Schema {
    object([
        ("url", string()),
        ("finalUrl", string()),
        ("status", number().int().nonnegative()),
        ("statusText", string()),
        ("contentType", string()),
        ("bytes", number().int().nonnegative()),
        ("durationMs", number().int().nonnegative()),
        ("result", string()),
        ("cacheHit", boolean()),
        ("redirects", array(web_fetch_redirect_schema())),
        ("artifactUri", string().optional()),
        ("artifactPath", string().optional()),
        ("truncated", boolean()),
    ])
    .strict()
}

/// `WebFetchOutputJsonSchema`.
pub fn web_fetch_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&web_fetch_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// A WebFetch call (`WebFetchToolCall`; `name` is always `"WebFetch"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFetchToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: WebFetchInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A WebFetch result (`WebFetchToolResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFetchToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: WebFetchOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

// -----------------------------------------------
// WebFetch Errors
// -----------------------------------------------

/// The error codes of WebFetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WebFetchErrorCode {
    /// `InvalidUrl`
    #[serde(rename = "webfetch_invalid_url")]
    InvalidUrl,
    /// `UnsupportedProtocol`
    #[serde(rename = "webfetch_unsupported_protocol")]
    UnsupportedProtocol,
    /// `CredentialsInUrl`
    #[serde(rename = "webfetch_credentials_in_url")]
    CredentialsInUrl,
    /// `MissingRedirectLocation`
    #[serde(rename = "webfetch_missing_redirect_location")]
    MissingRedirectLocation,
    /// `UnsafeRedirect`
    #[serde(rename = "webfetch_unsafe_redirect")]
    UnsafeRedirect,
    /// `EgressBlocked`
    #[serde(rename = "webfetch_egress_blocked")]
    EgressBlocked,
    /// `TooManyRedirects`
    #[serde(rename = "webfetch_too_many_redirects")]
    TooManyRedirects,
    /// `ResponseTooLarge`
    #[serde(rename = "webfetch_response_too_large")]
    ResponseTooLarge,
    /// `FetchFailed`
    #[serde(rename = "webfetch_fetch_failed")]
    FetchFailed,
    /// `ProcessingFailed`
    #[serde(rename = "webfetch_processing_failed")]
    ProcessingFailed,
}

impl WebFetchErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            WebFetchErrorCode::InvalidUrl => "webfetch_invalid_url",
            WebFetchErrorCode::UnsupportedProtocol => "webfetch_unsupported_protocol",
            WebFetchErrorCode::CredentialsInUrl => "webfetch_credentials_in_url",
            WebFetchErrorCode::MissingRedirectLocation => "webfetch_missing_redirect_location",
            WebFetchErrorCode::UnsafeRedirect => "webfetch_unsafe_redirect",
            WebFetchErrorCode::EgressBlocked => "webfetch_egress_blocked",
            WebFetchErrorCode::TooManyRedirects => "webfetch_too_many_redirects",
            WebFetchErrorCode::ResponseTooLarge => "webfetch_response_too_large",
            WebFetchErrorCode::FetchFailed => "webfetch_fetch_failed",
            WebFetchErrorCode::ProcessingFailed => "webfetch_processing_failed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_webfetch_input`).
        assert_eq!(
            serde_json::to_string(&web_fetch_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"url":{"type":"string","format":"uri","description":"The URL to fetch content from"},"prompt":{"type":"string","description":"The prompt to run on the fetched content"}},"required":["url","prompt"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
