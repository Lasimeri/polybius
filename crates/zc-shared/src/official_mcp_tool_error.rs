//! Port of `packages/shared/src/official-mcp-tool-error.ts`: the structured marker the official
//! server MCP sends when a tool call is blocked or fails.
//!
//! The server renders it as **the JSON text of the tool error content** (not `_meta`):
//! `{"error_code":"quota_exceeded","message":"...","request_id":"..."}`; see `ToolError.Error()`
//! in zcode-server `internal/domain/servermcp/toolerror.go`.
//!
//! It lives in shared because three consumers in different packages read it: the core of the
//! CLI (parses MCP results and carries the code into the tool result display), the row schema of
//! `zcode-protocol-v4/rows` (validates the code), and the UI (chooses the hint text and action
//! above the input box by code). All three must share one source, or a new code would be
//! recognised on one side and dropped on another.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;

/// The codes after which the client changes its interface.
///
/// The server also has `internal_error`, which is **deliberately absent**: it masks "every other
/// failure" (details stay in the server log); the user cannot solve it alone, so no hint should
/// appear.
pub const OFFICIAL_MCP_TOOL_ERROR_CODES: [OfficialMcpToolErrorCode; 2] = [
    OfficialMcpToolErrorCode::QuotaExceeded,
    OfficialMcpToolErrorCode::CodingPlanRequired,
];

/// One of [`OFFICIAL_MCP_TOOL_ERROR_CODES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialMcpToolErrorCode {
    /// `"quota_exceeded"`
    QuotaExceeded,
    /// `"coding_plan_required"`
    CodingPlanRequired,
}

impl OfficialMcpToolErrorCode {
    /// The code as the server writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            OfficialMcpToolErrorCode::QuotaExceeded => "quota_exceeded",
            OfficialMcpToolErrorCode::CodingPlanRequired => "coding_plan_required",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        OFFICIAL_MCP_TOOL_ERROR_CODES
            .into_iter()
            .find(|candidate| candidate.as_str() == code)
    }
}

/// A recognised official MCP tool error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialMcpToolError {
    /// The code.
    pub code: OfficialMcpToolErrorCode,
    /// The English readable text of the server; for logs and troubleshooting only, the interface
    /// text comes from i18n.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The server request id, to match the backend logs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

fn read_string(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim_matches(is_js_whitespace);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Parses the structured marker out of a tool error text.
///
/// Strict: the text must be a JSON object whose `error_code` is a known code, otherwise `None`.
/// There is no fallback on matching message text: that would break silently the moment the
/// server rewords a sentence.
pub fn parse_official_mcp_tool_error(text: &str) -> Option<OfficialMcpToolError> {
    let trimmed = text.trim_matches(is_js_whitespace);
    // The first character rules out most ordinary error texts before any JSON parse.
    if !trimmed.starts_with('{') {
        return None;
    }
    let payload: Value = serde_json::from_str(trimmed).ok()?;
    let record = payload.as_object()?;
    let code = read_string(record.get("error_code"))?;
    let code = OfficialMcpToolErrorCode::from_code(&code)?;
    Some(OfficialMcpToolError {
        code,
        message: read_string(record.get("message")),
        request_id: read_string(record.get("request_id")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_json(error: Option<OfficialMcpToolError>) -> Option<String> {
        error.map(|error| serde_json::to_string(&error).expect("serializes"))
    }

    // From test/officialMcpToolError.test.ts.
    #[test]
    fn parses_the_structured_marker() {
        assert_eq!(
            to_json(parse_official_mcp_tool_error(
                r#"{"error_code":"quota_exceeded","message":"daily quota exceeded for bucket search_image (5/5), retry tomorrow or upgrade your coding plan","request_id":"req-1"}"#
            ))
            .as_deref(),
            Some(
                r#"{"code":"quota_exceeded","message":"daily quota exceeded for bucket search_image (5/5), retry tomorrow or upgrade your coding plan","requestId":"req-1"}"#
            )
        );
        assert_eq!(
            to_json(parse_official_mcp_tool_error(
                r#"{"error_code":"coding_plan_required","message":"need a plan"}"#
            ))
            .as_deref(),
            Some(r#"{"code":"coding_plan_required","message":"need a plan"}"#)
        );
    }

    #[test]
    fn tolerates_surrounding_space_and_missing_optional_fields() {
        assert_eq!(
            to_json(parse_official_mcp_tool_error(
                r#"  {"error_code":"quota_exceeded"}  "#
            ))
            .as_deref(),
            Some(r#"{"code":"quota_exceeded"}"#)
        );
        assert_eq!(
            to_json(parse_official_mcp_tool_error(
                r#"{"error_code":"quota_exceeded","message":"   ","request_id":""}"#
            ))
            .as_deref(),
            Some(r#"{"code":"quota_exceeded"}"#)
        );
    }

    #[test]
    fn internal_error_unknown_codes_and_non_json_are_not_recognised() {
        let cases = [
            r#"{"error_code":"internal_error"}"#,
            r#"{"error_code":"whatever"}"#,
            r#"{"message":"no code"}"#,
            "daily quota exceeded for bucket search_image",
            "",
            "{ not json",
            r#"["quota_exceeded"]"#,
            "null",
        ];
        for text in cases {
            assert_eq!(parse_official_mcp_tool_error(text), None, "{text}");
        }
    }
}
