//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/ask-user-question.ts`: the
//! AskUserQuestion tool.
//!
//! The tool needs the user's interaction: the permission service always asks for it
//! (`tool.userInteraction`), the client shows the questions instead of an approval, and its
//! answer (`modify`) replaces the call's input with the questions plus the collected `answers`
//! and `annotations`. The handler only runs on such an answered input; it hands the answers
//! back, and the model reads them as one sentence ([`format_ask_user_question_model_content`]).
//!
//! The handler and the formatter work on the parsed JSON value, so that the answers keep the
//! order in which JavaScript enumerates them.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::ask_user_question::{
    ASK_USER_QUESTION_TOOL_NAME, ask_user_question_answered_input_schema,
    ask_user_question_input_json_schema, ask_user_question_input_schema,
    ask_user_question_output_json_schema, ask_user_question_output_schema,
};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_schema::issue::PathSegment;

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_ASK_USER_QUESTION_MODEL_BYTES: i64 = 100_000;

/// The provider description (`ASK_USER_QUESTION_DESCRIPTION`: the lines joined by newlines,
/// with a trailing newline).
pub fn ask_user_question_description() -> String {
    [
        "Use this tool only when you are blocked on a decision that is genuinely the user's to make: one you cannot resolve from the request, the code, or sensible defaults.",
        "",
        "Usage notes:",
        "- Users will always be able to select \"Other\" to provide custom text input",
        "- Use multiSelect: true to allow multiple answers to be selected for a question",
        "- If you recommend a specific option, make that the first option in the list and add \"(Recommended)\" at the end of the label",
        "",
        "Plan mode note: To switch into plan mode, use EnterPlanMode (not this tool). Once in plan mode, use this tool to clarify requirements or choose between approaches BEFORE finalizing your plan. Do NOT use this tool to ask \"Is my plan ready?\", \"Should I proceed?\", or otherwise reference \"the plan\" in questions \u{2014} the user cannot see the plan until you call ExitPlanMode for approval.",
        "",
        "Reserve this for decisions where the user's answer changes what you do next \u{2014} not for choices with a conventional default or facts you can verify in the codebase yourself. In those cases pick the obvious option, mention it in your response, and proceed.",
        "",
        "Preview feature:",
        "Use the optional `preview` field on options when presenting concrete artifacts that users need to visually compare:",
        "- ASCII mockups of UI layouts or components",
        "- Code snippets showing different implementations",
        "- Diagram variations",
        "- Configuration examples",
        "",
        "Preview content is rendered as markdown in a monospace box. Multi-line text with newlines is supported. When any option has a preview, the UI switches to a side-by-side layout with a vertical option list on the left and preview on the right. Do not use previews for simple preference questions where labels and descriptions suffice. Note: previews are only supported for single-select questions (not multiSelect).",
    ]
    .join("\n")
        + "\n"
}

/// The handler: the questions with the answers the permission stage collected. Before the
/// answers exist (or with a blank answer) it refuses to run.
fn ask_user_question_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = match zc_schema::zod3::parse(&ask_user_question_answered_input_schema(), input) {
        Ok(parsed) => parsed,
        Err(error) => {
            let issues: Vec<Value> = error
                .issues
                .iter()
                .map(|issue| {
                    let path: Vec<Value> = issue
                        .path
                        .iter()
                        .map(|segment| match segment {
                            PathSegment::Key(key) => Value::from(key.as_str()),
                            PathSegment::Index(index) => Value::from(*index),
                        })
                        .collect();
                    let mut record = Map::new();
                    record.insert("message".to_string(), Value::from(issue.message.as_str()));
                    record.insert("path".to_string(), Value::Array(path));
                    Value::Object(record)
                })
                .collect();
            let mut details = Map::new();
            details.insert("issues".to_string(), Value::Array(issues));
            details.insert(
                "toolCallId".to_string(),
                Value::from(context.tool_call_id.as_str()),
            );
            details.insert(
                "toolName".to_string(),
                Value::from(ASK_USER_QUESTION_TOOL_NAME),
            );
            return Err(Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                "AskUserQuestion requires user answers before execution",
                Some(CreateCoreErrorOptions {
                    context: Some(details),
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            )));
        }
    };
    let mut output = Map::new();
    output.insert(
        "questions".to_string(),
        parsed.get("questions").cloned().unwrap_or(Value::Null),
    );
    output.insert(
        "answers".to_string(),
        parsed
            .get("answers")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new())),
    );
    if let Some(annotations) = parsed.get("annotations") {
        output.insert("annotations".to_string(), annotations.clone());
    }
    Ok(Value::Object(output))
}

/// The AskUserQuestion entry.
pub fn ask_user_question_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability:
                "Ask the user multiple-choice clarification questions and continue with their answers"
                    .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: ask_user_question_input_json_schema(),
            output_schema: ask_user_question_output_json_schema(),
            strict: None,
            requires_user_interaction: Some(true),
            permission: ToolPermissionSpec {
                permission: "userInteraction.askQuestion".to_string(),
                reason: "AskUserQuestion pauses execution to collect answers from the user"
                    .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::UserInteraction,
                needs_approval: true,
                pattern_sources: vec![
                    ToolPermissionPatternSource::ToolName,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_ASK_USER_QUESTION_MODEL_BYTES,
                max_model_bytes: MAX_ASK_USER_QUESTION_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_ASK_USER_QUESTION_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 30_000,
                    max_ms: Some(30_000),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "AskUserQuestion was cancelled before answers were returned"
                    .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: false,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: None,
            always_load: None,
            search_hint: None,
            name: ASK_USER_QUESTION_TOOL_NAME.to_string(),
            description: Some(ask_user_question_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: Some(true),
            timeout_ms: Some(30_000),
            max_output_bytes: Some(MAX_ASK_USER_QUESTION_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::UserInteraction,
            risk_level: RiskLevel::Low,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(ask_user_question_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_ask_user_question_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(ask_user_question_input_schema()),
        runtime_output_schema: Some(ask_user_question_output_schema()),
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

/// What the model reads of the answers: none, some (with the number skipped) or all, each as
/// `"question"="answer"` with the selected preview and the user's notes.
pub fn format_ask_user_question_model_content(output: &Value) -> String {
    let empty = Map::new();
    let answers = output
        .get("answers")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    if answers.is_empty() {
        return "The user did not provide answers to these questions. Continue using your best judgment; do not treat this as a rejection or invent a user preference.".to_string();
    }
    let annotations = output.get("annotations").and_then(Value::as_object);
    let answers_text = zc_json::stringify::js_entries(answers)
        .into_iter()
        .map(|(question_text, answer)| {
            let annotation = annotations.and_then(|annotations| annotations.get(question_text));
            let mut parts = vec![format!("\"{question_text}\"=\"{}\"", js_string(answer))];
            if let Some(preview) = annotation
                .and_then(|annotation| annotation.get("preview"))
                .and_then(Value::as_str)
                .filter(|preview| !preview.is_empty())
            {
                parts.push(format!("selected preview:\n{preview}"));
            }
            if let Some(notes) = annotation
                .and_then(|annotation| annotation.get("notes"))
                .and_then(Value::as_str)
                .filter(|notes| !notes.is_empty())
            {
                parts.push(format!("user notes: {notes}"));
            }
            parts.join(" ")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let unanswered_count =
        output
            .get("questions")
            .and_then(Value::as_array)
            .map_or(0, |questions| {
                questions
                    .iter()
                    .filter(|question| {
                        let text = question
                            .get("question")
                            .and_then(Value::as_str)
                            .unwrap_or("undefined");
                        !answers.contains_key(text)
                    })
                    .count()
            });
    if unanswered_count > 0 {
        return format!(
            "The user answered some questions and skipped {unanswered_count}. Provided answers: {answers_text}. Continue with the provided answers and use your best judgment for the unanswered questions; do not invent user preferences."
        );
    }
    format!(
        "User has answered your questions: {answers_text}. You can now continue with the user's answers in mind."
    )
}

/// A value inside a template literal (the answers are strings; anything else prints as
/// JavaScript's `String()` would for the JSON kinds).
fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(_) => zc_json::stringify::to_string(value),
        Value::Array(items) => items.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_rt::CancelToken;

    fn questions() -> Value {
        json!([
            {"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server", "preview": "docker run postgres"}]},
            {"question": "Which features do you want?", "header": "Features", "multiSelect": true, "options": [{"label": "Search", "description": "Full text"}, {"label": "Export", "description": "CSV files"}]}
        ])
    }

    fn run(input: Value) -> Result<Value, ToolError> {
        let context = ToolExecutionContext::new("call_1", "s", "/w", "/w", CancelToken::new());
        ask_user_question_handler(&input, &context)
    }

    /// The handler's outputs and refusals (lanes/t3/block_a_probe.ts, `ask` lines).
    #[test]
    fn the_handler_runs_only_on_answered_input() {
        let unanswered = run(json!({"questions": questions()})).unwrap_err();
        assert_eq!(
            unanswered.message,
            "AskUserQuestion requires user answers before execution"
        );
        assert_eq!(unanswered.type_, CoreErrorType::ToolExecutionFailed);
        let blank = run(
            json!({"questions": questions(), "answers": {"Which database should we use?": "  "}}),
        )
        .unwrap_err();
        assert_eq!(
            blank.message,
            "AskUserQuestion requires user answers before execution"
        );
        let answered = run(json!({"questions": questions(), "answers": {"Which database should we use?": "Postgres", "Which features do you want?": "Search, Export"}, "annotations": {"Which database should we use?": {"preview": "docker run postgres", "notes": "use 16"}}})).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&answered),
            r#"{"questions":[{"question":"Which database should we use?","header":"Database","options":[{"label":"SQLite (Recommended)","description":"One file, no server"},{"label":"Postgres","description":"A server","preview":"docker run postgres"}],"multiSelect":false},{"question":"Which features do you want?","header":"Features","options":[{"label":"Search","description":"Full text"},{"label":"Export","description":"CSV files"}],"multiSelect":true}],"answers":{"Which database should we use?":"Postgres","Which features do you want?":"Search, Export"},"annotations":{"Which database should we use?":{"preview":"docker run postgres","notes":"use 16"}}}"#
        );
        assert_eq!(
            format_ask_user_question_model_content(&answered),
            "User has answered your questions: \"Which database should we use?\"=\"Postgres\" selected preview:\ndocker run postgres user notes: use 16, \"Which features do you want?\"=\"Search, Export\". You can now continue with the user's answers in mind."
        );
    }

    #[test]
    fn no_and_partial_answers_read_as_the_original() {
        assert_eq!(
            format_ask_user_question_model_content(
                &json!({"questions": questions(), "answers": {}})
            ),
            "The user did not provide answers to these questions. Continue using your best judgment; do not treat this as a rejection or invent a user preference."
        );
        assert_eq!(
            format_ask_user_question_model_content(
                &json!({"questions": questions(), "answers": {"Which features do you want?": "Search"}})
            ),
            "The user answered some questions and skipped 1. Provided answers: \"Which features do you want?\"=\"Search\". Continue with the provided answers and use your best judgment for the unanswered questions; do not invent user preferences."
        );
    }
}
