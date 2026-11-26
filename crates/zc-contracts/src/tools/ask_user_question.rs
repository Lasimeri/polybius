//! Port of `apps/zcode-cli/packages/contracts/src/tools/ask-user-question.ts`: the
//! AskUserQuestion tool, user clarification questions (references: interactive clarification
//! tool behavior).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the records keyed by
//! question text (`answers`, `annotations`) are `serde_json::Map` / `JsRecord`, which keep the
//! JavaScript key order; the HTML preview patterns are lazily compiled `JsRegex`es.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, object, record, string,
};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::JsRecord;
use crate::model::index::JsonSchema;

/// The tool name.
pub const ASK_USER_QUESTION_TOOL_NAME: &str = "AskUserQuestion";
/// The width of a question chip.
pub const ASK_USER_QUESTION_TOOL_CHIP_WIDTH: usize = 12;

fn case_insensitive(source: &str) -> JsRegex {
    JsRegex::new(source, "i").expect("the HTML preview patterns are valid")
}

static HTML_PREVIEW_MARKER_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| case_insensitive(r"<!doctype\b|<!--|<\/?\s*[a-z][a-z0-9:-]*(?:\s[^<>]*)?>"));
static HTML_PREVIEW_TAG_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| case_insensitive(r"<\/?\s*[a-z][a-z0-9:-]*(?:\s[^<>]*)?>"));
static HTML_PREVIEW_DOCUMENT_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| case_insensitive(r"<!doctype\b|<\/?\s*(?:html|body)\b"));
static HTML_PREVIEW_SCRIPT_STYLE_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| case_insensitive(r"<\/?\s*(?:script|style)\b"));

fn custom_issue(message: impl Into<String>, path: Vec<PathSegment>) -> IssueSpec {
    IssueSpec::new(IssueCode::Custom)
        .message(message)
        .path(path)
}

fn key(name: &str) -> PathSegment {
    PathSegment::Key(name.to_string())
}

/// One option of a question.
pub fn ask_user_question_option_schema() -> Schema {
    object([
        (
            "label",
            string().describe(
                "The display text for this option that the user will see and select. Should be concise (1-5 words) and clearly describe the choice.",
            ),
        ),
        (
            "description",
            string().describe(
                "Explanation of what this option means or what will happen if chosen. Useful for providing context about trade-offs or implications.",
            ),
        ),
        (
            "preview",
            string().optional().describe(
                "Optional preview content rendered when this option is focused. Use for mockups, code snippets, or visual comparisons that help users compare options. See the tool description for the expected content format.",
            ),
        ),
    ])
    .strict()
    .super_refine(|option: &Value, context: &mut RefineCtx| {
        if let Some(preview) = option.get("preview").and_then(Value::as_str) {
            validate_ask_user_question_preview(preview, context);
        }
    })
}

/// The type inferred from [`ask_user_question_option_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskUserQuestionOption {
    /// The display text.
    pub label: String,
    /// What the option means.
    pub description: String,
    /// The preview content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// One question.
pub fn ask_user_question_schema() -> Schema {
    object([
        (
            "question",
            string().describe(
                "The complete question to ask the user. Should be clear, specific, and end with a question mark. Example: \"Which library should we use for date formatting?\" If multiSelect is true, phrase it accordingly, e.g. \"Which features do you want to enable?\"",
            ),
        ),
        (
            "header",
            string().describe(
                "Very short label displayed as a chip/tag (max 12 chars). Examples: \"Auth method\", \"Library\", \"Approach\".",
            ),
        ),
        (
            "options",
            array(ask_user_question_option_schema()).min(2).max(4).describe(
                "The available choices for this question. Must have 2-4 options. Each option should be a distinct, mutually exclusive choice (unless multiSelect is enabled). There should be no 'Other' option, that will be provided automatically.",
            ),
        ),
        (
            "multiSelect",
            boolean().default_(false).describe(
                "Set to true to allow the user to select multiple options instead of just one. Use when choices are not mutually exclusive.",
            ),
        ),
    ])
    .strict()
    .super_refine(|question: &Value, context: &mut RefineCtx| {
        let labels: Vec<&str> = question
            .get("options")
            .and_then(Value::as_array)
            .map(|options| {
                options
                    .iter()
                    .filter_map(|option| option.get("label").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let unique: HashSet<&str> = labels.iter().copied().collect();
        if labels.len() != unique.len() {
            context.add_issue(custom_issue(
                "Option labels must be unique within each question",
                vec![key("options")],
            ));
        }
        if labels
            .iter()
            .any(|label| label.trim_matches(is_js_whitespace).to_lowercase() == "other")
        {
            context.add_issue(custom_issue(
                "Do not include an Other option; clients provide it automatically",
                vec![key("options")],
            ));
        }
    })
}

/// The type inferred from [`ask_user_question_schema`] (with `multiSelect` defaulted).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskUserQuestion {
    /// The question.
    pub question: String,
    /// The chip label.
    pub header: String,
    /// The choices.
    pub options: Vec<AskUserQuestionOption>,
    /// Multiple choices allowed.
    #[serde(default)]
    pub multi_select: bool,
}

/// A note on one answered question.
pub fn ask_user_question_annotation_schema() -> Schema {
    object([
        (
            "preview",
            string().optional().describe(
                "The preview content of the selected option, if the question used previews.",
            ),
        ),
        (
            "notes",
            string()
                .optional()
                .describe("Free-text notes the user added to their selection."),
        ),
    ])
    .strict()
}

/// The type inferred from [`ask_user_question_annotation_schema`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskUserQuestionAnnotation {
    /// The preview of the selected option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// The user's notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

fn ask_user_question_metadata_schema() -> Schema {
    object([(
        "source",
        string().optional().describe(
            "Optional identifier for the source of this question (e.g., \"remember\" for /remember command). Used for analytics tracking.",
        ),
    )])
    .strict()
}

/// The metadata of a call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskUserQuestionMetadata {
    /// Where the question comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

fn question_texts_are_unique(input: &Value, context: &mut RefineCtx) {
    let questions: Vec<&str> = input
        .get("questions")
        .and_then(Value::as_array)
        .map(|questions| {
            questions
                .iter()
                .filter_map(|question| question.get("question").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let unique: HashSet<&str> = questions.iter().copied().collect();
    if questions.len() != unique.len() {
        context.add_issue(custom_issue(
            "Question texts must be unique",
            vec![key("questions")],
        ));
    }
}

/// The input of AskUserQuestion.
pub fn ask_user_question_input_schema() -> Schema {
    object([
        (
            "questions",
            array(ask_user_question_schema())
                .min(1)
                .max(4)
                .describe("Questions to ask the user (1-4 questions)"),
        ),
        (
            "answers",
            record(string(), string())
                .optional()
                .describe("User answers collected by the permission component"),
        ),
        (
            "annotations",
            record(string(), ask_user_question_annotation_schema())
                .optional()
                .describe(
                    "Optional per-question annotations from the user (e.g., notes on preview selections). Keyed by question text.",
                ),
        ),
        (
            "metadata",
            ask_user_question_metadata_schema().optional().describe(
                "Optional metadata for tracking and analytics purposes. Not displayed to user.",
            ),
        ),
    ])
    .strict()
    .super_refine(question_texts_are_unique)
}

/// The type inferred from [`ask_user_question_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AskUserQuestionInput {
    /// The questions.
    pub questions: Vec<AskUserQuestion>,
    /// The answers keyed by question text (string values).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Map<String, Value>>,
    /// The annotations keyed by question text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<JsRecord<AskUserQuestionAnnotation>>,
    /// The metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<AskUserQuestionMetadata>,
}

/// The input once the permission stage collected the answers.
pub fn ask_user_question_answered_input_schema() -> Schema {
    ask_user_question_input_schema().super_refine(|input: &Value, context: &mut RefineCtx| {
        // The questions are optional clarification: the user may answer all, some or none;
        // only a missing `answers` field means the permission stage has not finished, and the
        // handler must not run early.
        let Some(answers) = input.get("answers").and_then(Value::as_object) else {
            context.add_issue(custom_issue(
                "Answers have not been collected yet",
                vec![key("answers")],
            ));
            return;
        };
        for (question, answer) in zc_json::stringify::js_entries(answers) {
            let blank = answer
                .as_str()
                .is_some_and(|text| text.trim_matches(is_js_whitespace).is_empty());
            if blank {
                context.add_issue(custom_issue(
                    format!("Blank answer is not allowed for question: {question}"),
                    vec![key("answers"), key(question)],
                ));
            }
        }
    })
}

/// The output of AskUserQuestion.
pub fn ask_user_question_output_schema() -> Schema {
    object([
        ("questions", array(ask_user_question_schema()).min(1).max(4)),
        (
            "answers",
            record(string(), string()).describe("User answers keyed by question text."),
        ),
        (
            "annotations",
            record(string(), ask_user_question_annotation_schema())
                .optional()
                .describe("Optional per-question annotations keyed by question text."),
        ),
    ])
    .strict()
}

/// The type inferred from [`ask_user_question_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AskUserQuestionOutput {
    /// The questions.
    pub questions: Vec<AskUserQuestion>,
    /// The answers keyed by question text (string values).
    pub answers: Map<String, Value>,
    /// The annotations keyed by question text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<JsRecord<AskUserQuestionAnnotation>>,
}

/// `AskUserQuestionInputJsonSchema`: the provider schema lists the defaulted `multiSelect` as
/// required.
pub fn ask_user_question_input_json_schema() -> JsonSchema {
    with_required_defaulted_multi_select(to_tool_json_schema(&ask_user_question_input_schema()))
}

/// `AskUserQuestionOutputJsonSchema`.
pub fn ask_user_question_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&ask_user_question_output_schema())
}

fn with_required_defaulted_multi_select(mut schema: JsonSchema) -> JsonSchema {
    let question_item = schema
        .get_mut("properties")
        .and_then(|properties| properties.get_mut("questions"))
        .and_then(|questions| questions.get_mut("items"));
    let Some(Value::Array(required)) = question_item.and_then(|item| item.get_mut("required"))
    else {
        return schema;
    };
    // In the provider-visible schema `multiSelect` has a default of false but still appears in
    // `required`; the runtime default keeps letting old calls omit the field.
    if !required.iter().any(|name| name == "multiSelect") {
        required.push(Value::String("multiSelect".to_string()));
    }
    schema
}

fn validate_ask_user_question_preview(preview: &str, context: &mut RefineCtx) {
    if !HTML_PREVIEW_MARKER_PATTERN.is_match(preview) {
        return;
    }
    if HTML_PREVIEW_DOCUMENT_PATTERN.is_match(preview) {
        context.add_issue(custom_issue(
            "HTML preview must be a fragment without html, body, or doctype",
            vec![key("preview")],
        ));
    }
    if HTML_PREVIEW_SCRIPT_STYLE_PATTERN.is_match(preview) {
        context.add_issue(custom_issue(
            "HTML preview cannot contain script or style tags",
            vec![key("preview")],
        ));
    }
    if !HTML_PREVIEW_TAG_PATTERN.is_match(preview) {
        context.add_issue(custom_issue(
            "HTML preview must contain an HTML tag",
            vec![key("preview")],
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_ask_user_question_input`).
        assert_eq!(
            serde_json::to_string(&ask_user_question_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"questions":{"type":"array","items":{"type":"object","properties":{"question":{"type":"string","description":"The complete question to ask the user. Should be clear, specific, and end with a question mark. Example: \"Which library should we use for date formatting?\" If multiSelect is true, phrase it accordingly, e.g. \"Which features do you want to enable?\""},"header":{"type":"string","description":"Very short label displayed as a chip/tag (max 12 chars). Examples: \"Auth method\", \"Library\", \"Approach\"."},"options":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string","description":"The display text for this option that the user will see and select. Should be concise (1-5 words) and clearly describe the choice."},"description":{"type":"string","description":"Explanation of what this option means or what will happen if chosen. Useful for providing context about trade-offs or implications."},"preview":{"type":"string","description":"Optional preview content rendered when this option is focused. Use for mockups, code snippets, or visual comparisons that help users compare options. See the tool description for the expected content format."}},"required":["label","description"],"additionalProperties":false},"minItems":2,"maxItems":4,"description":"The available choices for this question. Must have 2-4 options. Each option should be a distinct, mutually exclusive choice (unless multiSelect is enabled). There should be no 'Other' option, that will be provided automatically."},"multiSelect":{"type":"boolean","default":false,"description":"Set to true to allow the user to select multiple options instead of just one. Use when choices are not mutually exclusive."}},"required":["question","header","options","multiSelect"],"additionalProperties":false},"minItems":1,"maxItems":4,"description":"Questions to ask the user (1-4 questions)"},"answers":{"type":"object","additionalProperties":{"type":"string"},"description":"User answers collected by the permission component","propertyNames":{"type":"string"}},"annotations":{"type":"object","additionalProperties":{"type":"object","properties":{"preview":{"type":"string","description":"The preview content of the selected option, if the question used previews."},"notes":{"type":"string","description":"Free-text notes the user added to their selection."}},"additionalProperties":false},"description":"Optional per-question annotations from the user (e.g., notes on preview selections). Keyed by question text.","propertyNames":{"type":"string"}},"metadata":{"type":"object","properties":{"source":{"type":"string","description":"Optional identifier for the source of this question (e.g., \"remember\" for /remember command). Used for analytics tracking."}},"additionalProperties":false,"description":"Optional metadata for tracking and analytics purposes. Not displayed to user."}},"required":["questions"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    fn question(labels: &[&str], preview: Option<&str>) -> Value {
        let options: Vec<Value> = labels
            .iter()
            .map(|label| match preview {
                Some(preview) => json!({"label": label, "description": "d", "preview": preview}),
                None => json!({"label": label, "description": "d"}),
            })
            .collect();
        json!({"question": "Q?", "header": "H", "options": options})
    }

    fn messages(schema: &Schema, input: Value) -> Vec<String> {
        match zc_schema::zod3::parse(schema, &input) {
            Ok(_) => Vec::new(),
            Err(error) => error
                .issues
                .iter()
                .map(|issue| issue.message.clone())
                .collect(),
        }
    }

    #[test]
    fn options_must_be_unique_and_never_other() {
        let schema = ask_user_question_input_schema();
        assert_eq!(
            messages(
                &schema,
                json!({"questions": [question(&["A", " other "], None)]})
            ),
            ["Do not include an Other option; clients provide it automatically"]
        );
        assert_eq!(
            messages(&schema, json!({"questions": [question(&["A", "A"], None)]})),
            ["Option labels must be unique within each question"]
        );
    }

    #[test]
    fn html_previews_must_be_fragments_without_scripts() {
        let schema = ask_user_question_input_schema();
        assert_eq!(
            messages(
                &schema,
                json!({"questions": [question(&["A", "B"], Some("<html><script>x</script></html>"))]})
            ),
            [
                "HTML preview must be a fragment without html, body, or doctype",
                "HTML preview cannot contain script or style tags",
                "HTML preview must be a fragment without html, body, or doctype",
                "HTML preview cannot contain script or style tags",
            ]
        );
        assert!(
            messages(
                &schema,
                json!({"questions": [question(&["A", "B"], Some("plain <b>bold</b>"))]})
            )
            .is_empty()
        );
    }

    #[test]
    fn answered_input_needs_answers_without_blanks() {
        let schema = ask_user_question_answered_input_schema();
        assert_eq!(
            messages(&schema, json!({"questions": [question(&["A", "B"], None)]})),
            ["Answers have not been collected yet"]
        );
        assert_eq!(
            messages(
                &schema,
                json!({"questions": [question(&["A", "B"], None)], "answers": {"Q?": "  "}})
            ),
            ["Blank answer is not allowed for question: Q?"]
        );
    }
}
