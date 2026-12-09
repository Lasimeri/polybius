//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/tool-result.ts`: token usage info,
//! the text and model content of a tool result, its error flag, MCP tool names and the parallel
//! group of a call.
//!
//! Differences forced by the types:
//! - `ReturnType<typeof toTokenUsageInfo>` is the contracts' `TokenUsageInfo`; its parameter
//!   (an object of six optional token counts) is the contracts' `ModelUsage`.
//! - `ToolExecutionResult.output` is a `serde_json::Value` (lane t7), which has no `undefined`:
//!   the original's `output === undefined` branch (text `""`) has no Rust input, and `null`
//!   prints `"null"` as in the original.
//! - `stringifyForEstimation` takes a `Value`: `JSON.stringify` cannot fail or return
//!   `undefined` for one, so the original's `catch` and `String(value)` fallbacks have no Rust
//!   input.
//! - The anonymous result of `parseMcpToolName` is [`ParsedMcpToolName`].

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::{CacheTokens, TokenUsageInfo};
use zc_contracts::interfaces::shared::ToolCallId;
use zc_contracts::model::index::{ModelMessageContent, ModelUsage, model_message_content_to_text};
use zc_json::stringify::to_string;

use crate::tool::handlers::bash_model_content::is_bash_output_provider_error;
use crate::tool::scheduler::ToolSchedule;
use crate::tool::types::ToolExecutionResult;

/// `emptyTokenUsageInfo`.
pub fn empty_token_usage_info() -> TokenUsageInfo {
    TokenUsageInfo {
        total: None,
        input: 0,
        output: 0,
        reasoning: 0,
        cache: CacheTokens { read: 0, write: 0 },
    }
}

/// `toTokenUsageInfo`.
pub fn to_token_usage_info(usage: Option<&ModelUsage>) -> TokenUsageInfo {
    TokenUsageInfo {
        total: usage.and_then(|usage| usage.total_tokens),
        input: usage.and_then(|usage| usage.input_tokens).unwrap_or(0),
        output: usage.and_then(|usage| usage.output_tokens).unwrap_or(0),
        reasoning: usage.and_then(|usage| usage.reasoning_tokens).unwrap_or(0),
        cache: CacheTokens {
            read: usage.and_then(|usage| usage.cache_read_tokens).unwrap_or(0),
            write: usage
                .and_then(|usage| usage.cache_write_tokens)
                .unwrap_or(0),
        },
    }
}

/// `toRecordInput`: an object as it is; anything else as `{ value: input }`.
pub fn to_record_input(input: &Value) -> Map<String, Value> {
    if let Value::Object(record) = input {
        return record.clone();
    }
    let mut record = Map::new();
    record.insert("value".to_string(), input.clone());
    record
}

/// `stringifyToolResultOutput`.
pub fn stringify_tool_result_output(result: &ToolExecutionResult) -> String {
    if let Some(model_content) = &result.model_content {
        return match model_content {
            ModelMessageContent::Text(text) => text.clone(),
            ModelMessageContent::Blocks(_) => model_message_content_to_text(model_content),
        };
    }
    if !result.success
        && let Some(error) = &result.error
        && !error.message.is_empty()
    {
        return error.message.clone();
    }
    if let Value::String(output) = &result.output {
        return output.clone();
    }
    to_string(&result.output)
}

/// `modelContentForToolResult`.
pub fn model_content_for_tool_result(result: &ToolExecutionResult) -> ModelMessageContent {
    if let Some(model_content) = &result.model_content {
        return model_content.clone();
    }
    ModelMessageContent::Text(stringify_tool_result_output(result))
}

/// `isErrorForToolResult`.
pub fn is_error_for_tool_result(result: &ToolExecutionResult) -> bool {
    if !result.success {
        return true;
    }
    if !is_record(&result.output) {
        return false;
    }
    let Some(output) = result.output.as_object() else {
        return false;
    };

    let explicit_is_error = match output.get("isError") {
        Some(value) if !value.is_null() => Some(value),
        _ => output.get("is_error"),
    };
    if let Some(Value::Bool(explicit_is_error)) = explicit_is_error {
        return *explicit_is_error;
    }

    if result.tool_name == "Bash"
        && let Some(Value::Bool(interrupted)) = output.get("interrupted")
    {
        if is_bash_output_provider_error(&result.output) {
            return true;
        }
        return *interrupted;
    }

    false
}

/// `stringifyForEstimation`.
pub fn stringify_for_estimation(value: &Value) -> String {
    to_string(value)
}

/// `isRecord`.
fn is_record(value: &Value) -> bool {
    value.is_object()
}

/// The result of [`parse_mcp_tool_name`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMcpToolName {
    /// `serverName`.
    pub server_name: String,
    /// `toolName`.
    pub tool_name: String,
}

/// `parseMcpToolName`: `mcp__<server>__<tool>`, the tool part joined back with `__`.
pub fn parse_mcp_tool_name(name: &str) -> Option<ParsedMcpToolName> {
    if !name.starts_with("mcp__") {
        return None;
    }
    let mut segments = name.split("__").skip(1);
    let server_name = segments.next().unwrap_or_default();
    let tool_parts: Vec<&str> = segments.collect();
    if server_name.is_empty() || tool_parts.is_empty() {
        return None;
    }
    Some(ParsedMcpToolName {
        server_name: server_name.to_string(),
        tool_name: tool_parts.join("__"),
    })
}

/// `findParallelGroupIndex`: the index of the group holding the call, `-1` when none does.
pub fn find_parallel_group_index(schedule: &ToolSchedule, tool_call_id: &ToolCallId) -> i64 {
    schedule
        .parallel_groups
        .iter()
        .position(|group| group.contains(tool_call_id))
        .map_or(-1, |index| index as i64)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::model::index::{ModelMessageContentBlock, ModelTextContentBlock};

    use super::*;
    use crate::tool::types::ToolExecutionError;

    /// `toolResult` of tests/tool-result-error.test.ts.
    fn tool_result(
        output: Value,
        success: Option<bool>,
        tool_name: Option<&str>,
    ) -> ToolExecutionResult {
        ToolExecutionResult {
            tool_call_id: "call_test".to_string(),
            tool_name: tool_name.unwrap_or("Test").to_string(),
            success: success.unwrap_or(true),
            output,
            turn_control: None,
            follow_up_user_input: None,
            model_content: None,
            error: None,
            duration_ms: 1,
            started_at: 0,
            completed_at: 0,
            display: None,
            read_file_state_metadata: None,
            serialization: None,
            performance: None,
        }
    }

    // tests/tool-result-error.test.ts: "uses explicit tool output error flags and execution
    // failures".
    #[test]
    fn uses_explicit_tool_output_error_flags_and_execution_failures() {
        assert!(is_error_for_tool_result(&tool_result(
            json!("boom"),
            Some(false),
            None
        )));
        assert!(is_error_for_tool_result(&tool_result(
            json!({"isError": true}),
            None,
            None
        )));
        assert!(is_error_for_tool_result(&tool_result(
            json!({"is_error": true}),
            None,
            None
        )));
    }

    // tests/tool-result-error.test.ts: "marks interrupted and failed Bash commands as is_error".
    #[test]
    fn marks_interrupted_and_failed_bash_commands_as_is_error() {
        assert!(is_error_for_tool_result(&tool_result(
            json!({"interrupted": true, "status": "cancelled"}),
            None,
            Some("Bash"),
        )));
        assert!(is_error_for_tool_result(&tool_result(
            json!({"exitCode": 1, "interrupted": false, "status": "failed"}),
            None,
            Some("Bash"),
        )));
        assert!(!is_error_for_tool_result(&tool_result(
            json!({
                "exitCode": 1,
                "interrupted": false,
                "returnCodeInterpretation": "No matches found",
                "status": "failed"
            }),
            None,
            Some("Bash"),
        )));
    }

    #[test]
    fn token_usage_matches_the_original() {
        let printed = |info: TokenUsageInfo| serde_json::to_value(info).expect("usage serializes");
        let zero = json!({"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}});
        assert_eq!(printed(empty_token_usage_info()), zero);
        assert_eq!(printed(to_token_usage_info(None)), zero);
        let full = ModelUsage {
            input_tokens: Some(1),
            output_tokens: Some(2),
            total_tokens: Some(3),
            reasoning_tokens: Some(4),
            cache_read_tokens: Some(5),
            cache_write_tokens: Some(6),
            ..ModelUsage::default()
        };
        assert_eq!(
            printed(to_token_usage_info(Some(&full))),
            json!({"total":3,"input":1,"output":2,"reasoning":4,"cache":{"read":5,"write":6}})
        );
        let partial = ModelUsage {
            output_tokens: Some(7),
            ..ModelUsage::default()
        };
        assert_eq!(
            printed(to_token_usage_info(Some(&partial))),
            json!({"input":0,"output":7,"reasoning":0,"cache":{"read":0,"write":0}})
        );
    }

    #[test]
    fn record_input_and_estimation_text_match_the_original() {
        let records = [
            (json!({"a": 1}), json!({"a": 1})),
            (json!([1, 2]), json!({"value": [1, 2]})),
            (json!("s"), json!({"value": "s"})),
            (json!(3), json!({"value": 3})),
            (json!(null), json!({"value": null})),
            (json!(true), json!({"value": true})),
        ];
        for (input, expected) in records {
            assert_eq!(Value::Object(to_record_input(&input)), expected);
        }
        let estimations = [
            (json!({"a": 1}), r#"{"a":1}"#),
            (json!("s"), r#""s""#),
            (json!(1.5), "1.5"),
            (json!(null), "null"),
            (json!([1]), "[1]"),
        ];
        for (value, expected) in estimations {
            assert_eq!(stringify_for_estimation(&value), expected);
        }
    }

    #[test]
    fn output_text_and_model_content_match_the_original() {
        let text = |text: &str| ModelMessageContent::Text(text.to_string());
        let block = |text: &str| {
            ModelMessageContentBlock::Text(ModelTextContentBlock {
                text: text.to_string(),
            })
        };
        let with = |output: Value,
                    success: bool,
                    model_content: Option<ModelMessageContent>,
                    error: Option<&str>| {
            let mut result = tool_result(output, Some(success), Some("T"));
            result.model_content = model_content;
            result.error = error.map(|message| ToolExecutionError {
                code: None,
                detail: None,
                type_: "Error".to_string(),
                message: message.to_string(),
                reason_source: None,
                stack: None,
            });
            result
        };
        let blocks = ModelMessageContent::Blocks(vec![block("a"), block("b")]);
        let cases = [
            (
                with(json!("text"), true, Some(text("model")), None),
                "model",
                text("model"),
            ),
            (
                with(json!("text"), true, Some(blocks.clone()), None),
                "a\n\nb",
                blocks,
            ),
            (
                with(json!("out"), false, None, Some("boom")),
                "boom",
                text("boom"),
            ),
            (
                with(json!("out"), false, None, Some("")),
                "out",
                text("out"),
            ),
            (
                with(json!("plain"), true, None, None),
                "plain",
                text("plain"),
            ),
            (
                with(json!({"b": 1, "a": [1, "x"]}), true, None, None),
                r#"{"b":1,"a":[1,"x"]}"#,
                text(r#"{"b":1,"a":[1,"x"]}"#),
            ),
            (with(json!(null), true, None, None), "null", text("null")),
            (with(json!(2.5), true, None, None), "2.5", text("2.5")),
        ];
        for (result, expected_text, expected_content) in cases {
            assert_eq!(stringify_tool_result_output(&result), expected_text);
            assert_eq!(model_content_for_tool_result(&result), expected_content);
        }
    }

    #[test]
    fn mcp_names_and_parallel_groups_match_the_original() {
        let parsed = |server: &str, tool: &str| {
            Some(ParsedMcpToolName {
                server_name: server.to_string(),
                tool_name: tool.to_string(),
            })
        };
        let names = [
            ("mcp__srv__tool", parsed("srv", "tool")),
            ("mcp__srv__a__b", parsed("srv", "a__b")),
            ("mcp__srv", None),
            ("mcp____t", None),
            ("Read", None),
            ("mcp__s__", parsed("s", "")),
        ];
        for (name, expected) in names {
            assert_eq!(parse_mcp_tool_name(name), expected, "{name}");
        }
        let schedule = ToolSchedule {
            items: Vec::new(),
            parallel_groups: vec![
                vec!["a".to_string(), "b".to_string()],
                vec!["c".to_string()],
            ],
            execution_order: vec!["a".to_string(), "b".to_string(), "c".to_string()],
        };
        let groups = [("a", 0), ("c", 1), ("z", -1)];
        for (id, expected) in groups {
            assert_eq!(
                find_parallel_group_index(&schedule, &id.to_string()),
                expected
            );
        }
    }
}
