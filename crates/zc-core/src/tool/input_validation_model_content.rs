//! Port of `apps/zcode-cli/packages/core/src/tool/input-validation-model-content.ts` (376
//! lines): the provider-visible content of the first input validation failure of a model's
//! tool arguments. The JSON Schema issues give the target field structure, the runtime (zod)
//! issues say which errors really exist; the projection pairs them one to one and formats the
//! parameter problems as sentences, everything else as the issues' JSON.
//!
//! Differences from the original:
//! - `entry.inputSchema` is the declaration's `input_schema`.
//! - A runtime issue is a JSON object (`RuntimeInputValidationIssue`); its number path segments
//!   are zod array indices, so a number that is not a non-negative integer makes the path
//!   unreadable (the original would carry it).
//! - `JSON.stringify(issues, bigintReplacer, 2)` has no bigint to replace: an issue value is a
//!   JSON value.
//! - `issue.message.match(/received (\w+)/)?.[1]` is [`received_word`] (the same leftmost match,
//!   `\w` being the ASCII word characters).
//! - The runtime union expansion borrows the nested issues instead of copying them; the `Set` /
//!   `Map` bookkeeping of the projection is a `HashSet` / `HashMap` over the same keys.
//!
//! The tests are the original's `tests/tool-input-validation-error.test.ts` (at the level of
//! the content string; its executor wrapping belongs to `tool/executor`) and cases pinned by
//! `lanes/t8/step5_probe.ts`.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};
use zc_contracts::model::index::JsonSchema;
use zc_json::stringify::{to_string, to_string_pretty};

use super::input_normalization::RuntimeInputValidationIssue;
use super::tool_input_validation_issues::{
    CreateInvalidFormatIssueOptions, CreateTooBigIssueOptions, CreateTooSmallIssueOptions,
    ToolInputInvalidFormatIssueOrigin, ToolInputTooSmallIssueOrigin, ToolInputValidationIssue,
    ToolInputValidationPath, ToolInputValidationPathSegment, create_custom_issue,
    create_invalid_format_issue, create_too_big_issue, create_too_small_issue,
};
use super::types::ToolEntry;

/// `createInitialInputValidationModelContent`.
pub fn create_initial_input_validation_model_content(
    entry: &ToolEntry,
    json_issues: &[ToolInputValidationIssue],
    runtime_issues: Option<&[RuntimeInputValidationIssue]>,
) -> String {
    let issues = project_initial_model_validation_issues(
        &entry.declaration.input_schema,
        json_issues,
        runtime_issues,
    );
    format!(
        "<tool_use_error>InputValidationError: {}</tool_use_error>",
        format_tool_input_validation_error(&entry.metadata.name, &issues)
    )
}

/// One row of `wrongTypes`.
struct WrongType<'a> {
    expected: &'a str,
    param: String,
    received: &'a str,
}

/// `formatToolInputValidationError`.
pub fn format_tool_input_validation_error(
    tool_name: &str,
    issues: &[ToolInputValidationIssue],
) -> String {
    let missing_parameters: Vec<String> = issues
        .iter()
        .filter(|issue| {
            matches!(issue, ToolInputValidationIssue::InvalidType(_))
                && issue.message().contains("received undefined")
        })
        .map(|issue| format_validation_path(issue.path()))
        .collect();
    let unexpected_parameters: Vec<&str> = issues
        .iter()
        .flat_map(|issue| match issue {
            ToolInputValidationIssue::UnrecognizedKeys(issue) => issue.keys.as_slice(),
            _ => &[],
        })
        .map(String::as_str)
        .collect();
    let wrong_types: Vec<WrongType<'_>> = issues
        .iter()
        .filter_map(|issue| {
            let ToolInputValidationIssue::InvalidType(issue) = issue else {
                return None;
            };
            if issue.message.contains("received undefined") {
                return None;
            }
            Some(WrongType {
                expected: &issue.expected,
                param: format_validation_path(&issue.path),
                received: received_word(&issue.message).unwrap_or("unknown"),
            })
        })
        .collect();

    let lines: Vec<String> = missing_parameters
        .iter()
        .map(|parameter| format!("The required parameter `{parameter}` is missing"))
        .chain(
            unexpected_parameters
                .iter()
                .map(|parameter| format!("An unexpected parameter `{parameter}` was provided")),
        )
        .chain(wrong_types.iter().map(
            |WrongType {
                 expected,
                 param,
                 received,
             }| {
                format!(
                    "The parameter `{param}` type is expected as `{expected}` but provided as \
                     `{received}`"
                )
            },
        ))
        .collect();
    if !lines.is_empty() {
        return format!(
            "{tool_name} failed due to the following {}:\n{}",
            if lines.len() > 1 { "issues" } else { "issue" },
            lines.join("\n")
        );
    }

    serde_json::to_value(issues)
        .map(|issues| to_string_pretty(&issues, 2))
        .unwrap_or_else(|_| "[]".to_string())
}

fn project_initial_model_validation_issues(
    input_schema: &JsonSchema,
    json_issues: &[ToolInputValidationIssue],
    runtime_issues: Option<&[RuntimeInputValidationIssue]>,
) -> Vec<ToolInputValidationIssue> {
    let Some(runtime_issues) = runtime_issues.filter(|issues| !issues.is_empty()) else {
        return json_issues.to_vec();
    };

    let runtime_issues: Vec<&RuntimeInputValidationIssue> = runtime_issues.iter().collect();
    let expanded_runtime_issues = expand_runtime_issues(&runtime_issues, json_issues);
    let mut matched_runtime_issues: HashSet<usize> = HashSet::new();
    let mut matched_json_issues: HashMap<usize, &ToolInputValidationIssue> = HashMap::new();
    let mut json_projection: Vec<ToolInputValidationIssue> = Vec::new();
    let mut json_projection_identities: HashSet<String> = HashSet::new();

    // The runtime issues decide whether an error really exists, the JSON issues give the target
    // field structure. A one to one mapping comes first, so that the two ordered lists are not
    // simply concatenated, which would break the order of the field checks.
    for json_issue in json_issues {
        let matching_runtime_index =
            expanded_runtime_issues
                .iter()
                .enumerate()
                .position(|(index, runtime_issue)| {
                    !matched_runtime_issues.contains(&index)
                        && runtime_issue_matches_json_issue(runtime_issue, json_issue)
                });
        if matching_runtime_index.is_none()
            && !is_provider_only_structural_issue(json_issue, input_schema)
        {
            continue;
        }
        if let Some(matching_runtime_index) = matching_runtime_index {
            matched_runtime_issues.insert(matching_runtime_index);
            matched_json_issues.insert(matching_runtime_index, json_issue);
        }
        let identity = tool_input_issue_identity(json_issue);
        if json_projection_identities.contains(&identity) {
            continue;
        }
        json_projection_identities.insert(identity);
        json_projection.push(json_issue.clone());
    }

    // Parameter errors make the formatter leave out every other issue, so the JSON projection
    // is used as it is: it keeps the target traversal order of missing / unexpected / wrong
    // type.
    if json_projection.iter().any(is_parameter_formatter_issue) {
        return json_projection;
    }

    let mut runtime_projection: Vec<ToolInputValidationIssue> = Vec::new();
    let mut runtime_projection_identities: HashSet<String> = HashSet::new();
    for (index, runtime_issue) in expanded_runtime_issues.iter().enumerate() {
        let issue = match matched_json_issues.get(&index) {
            Some(issue) => Some((*issue).clone()),
            None => canonicalize_runtime_only_issue(runtime_issue, input_schema),
        };
        let Some(issue) = issue else {
            continue;
        };
        let identity = tool_input_issue_identity(&issue);
        if runtime_projection_identities.contains(&identity) {
            continue;
        }
        runtime_projection_identities.insert(identity);
        runtime_projection.push(issue);
    }

    // A non-standard runtime schema may answer success=false without a readable issue; then
    // the full JSON Schema result stays, and the provider-visible error must not degrade into
    // an empty array.
    if !runtime_projection.is_empty() {
        order_runtime_fallback_issues(&runtime_projection)
    } else {
        json_issues.to_vec()
    }
}

fn is_parameter_formatter_issue(issue: &ToolInputValidationIssue) -> bool {
    matches!(
        issue,
        ToolInputValidationIssue::InvalidType(_) | ToolInputValidationIssue::UnrecognizedKeys(_)
    )
}

fn order_runtime_fallback_issues(
    issues: &[ToolInputValidationIssue],
) -> Vec<ToolInputValidationIssue> {
    let mut ordered = issues.to_vec();

    // The local parser records the array bounds before it parses the items; the target version
    // records them after the items. Apart from this one confirmed version difference the
    // runtime parser's own issue order stays.
    for issue_index in (0..ordered.len()).rev() {
        if !is_array_bound_issue(&ordered[issue_index]) {
            continue;
        }

        let last_descendant_index =
            (issue_index + 1..ordered.len())
                .rev()
                .find(|&candidate_index| {
                    is_strict_descendant_path(
                        ordered[candidate_index].path(),
                        ordered[issue_index].path(),
                    )
                });
        let Some(last_descendant_index) = last_descendant_index else {
            continue;
        };

        let issue = ordered.remove(issue_index);
        ordered.insert(last_descendant_index, issue);
    }

    ordered
}

fn is_array_bound_issue(issue: &ToolInputValidationIssue) -> bool {
    match issue {
        ToolInputValidationIssue::TooBig(issue) => {
            issue.origin == ToolInputTooSmallIssueOrigin::Array
        }
        ToolInputValidationIssue::TooSmall(issue) => {
            issue.origin == ToolInputTooSmallIssueOrigin::Array
        }
        _ => false,
    }
}

fn is_strict_descendant_path(
    candidate: &[ToolInputValidationPathSegment],
    parent: &[ToolInputValidationPathSegment],
) -> bool {
    candidate.len() > parent.len()
        && parent
            .iter()
            .enumerate()
            .all(|(index, segment)| candidate[index] == *segment)
}

fn expand_runtime_issues<'a>(
    runtime_issues: &[&'a RuntimeInputValidationIssue],
    json_issues: &[ToolInputValidationIssue],
) -> Vec<&'a RuntimeInputValidationIssue> {
    let mut expanded: Vec<&'a RuntimeInputValidationIssue> = Vec::new();
    for &issue in runtime_issues {
        let has_json_union = json_issues
            .iter()
            .any(|json_issue| runtime_issue_matches_json_issue(issue, json_issue));
        let union_issues = if has_json_union {
            Vec::new()
        } else {
            read_runtime_union_issues(issue)
        };
        if !union_issues.is_empty() {
            expanded.extend(expand_runtime_issues(&union_issues, json_issues));
        } else {
            expanded.push(issue);
        }
    }
    expanded
}

fn read_runtime_union_issues(
    issue: &RuntimeInputValidationIssue,
) -> Vec<&RuntimeInputValidationIssue> {
    if issue.get("code").and_then(Value::as_str) != Some("invalid_union") {
        return Vec::new();
    }
    let Some(union_errors) = issue.get("unionErrors").and_then(Value::as_array) else {
        return Vec::new();
    };

    union_errors
        .iter()
        .flat_map(|union_error| {
            let Some(issues) = union_error
                .as_object()
                .and_then(|union_error| union_error.get("issues"))
                .and_then(Value::as_array)
            else {
                return Vec::new();
            };
            issues.iter().filter_map(Value::as_object).collect()
        })
        .collect()
}

fn runtime_issue_matches_json_issue(
    runtime_issue: &RuntimeInputValidationIssue,
    json_issue: &ToolInputValidationIssue,
) -> bool {
    let Some(runtime_path) = read_runtime_issue_path(runtime_issue) else {
        return false;
    };
    if !same_validation_path(&runtime_path, json_issue.path()) {
        return false;
    }

    let runtime_code = normalize_runtime_issue_code(runtime_issue.get("code"));
    if runtime_code == Some(json_issue.code()) {
        return true;
    }

    // The old parser reports a missing enum/literal as invalid_type; the target issue is
    // invalid_value.
    runtime_issue.get("code").and_then(Value::as_str) == Some("invalid_type")
        && runtime_issue.get("received").and_then(Value::as_str) == Some("undefined")
        && matches!(json_issue, ToolInputValidationIssue::InvalidValue(_))
}

fn canonicalize_runtime_only_issue(
    issue: &RuntimeInputValidationIssue,
    input_schema: &JsonSchema,
) -> Option<ToolInputValidationIssue> {
    let path = read_runtime_issue_path(issue)?;
    let code = issue.get("code").and_then(Value::as_str)?;

    match code {
        "custom" => Some(create_custom_issue(&read_runtime_issue_message(issue), &path).into()),
        "invalid_string" => canonicalize_runtime_string_issue(issue, &path, input_schema),
        "too_big" => {
            let origin = read_runtime_issue_origin(issue);
            match (origin, issue.get("maximum").and_then(Value::as_f64)) {
                (Some(origin), Some(maximum)) => Some(
                    create_too_big_issue(
                        origin,
                        maximum,
                        &path,
                        Some(CreateTooBigIssueOptions {
                            exact: Some(issue.get("exact") == Some(&Value::Bool(true))),
                            inclusive: Some(issue.get("inclusive") != Some(&Value::Bool(false))),
                        }),
                    )
                    .into(),
                ),
                _ => None,
            }
        }
        "too_small" => {
            let origin = read_runtime_issue_origin(issue);
            match (origin, issue.get("minimum").and_then(Value::as_f64)) {
                (Some(origin), Some(minimum)) => Some(
                    create_too_small_issue(
                        origin,
                        minimum,
                        &path,
                        Some(CreateTooSmallIssueOptions {
                            exact: Some(issue.get("exact") == Some(&Value::Bool(true))),
                            inclusive: Some(issue.get("inclusive") != Some(&Value::Bool(false))),
                        }),
                    )
                    .into(),
                ),
                _ => None,
            }
        }
        _ => None,
    }
}

fn canonicalize_runtime_string_issue(
    issue: &RuntimeInputValidationIssue,
    path: &[ToolInputValidationPathSegment],
    input_schema: &JsonSchema,
) -> Option<ToolInputValidationIssue> {
    let validation = issue.get("validation").and_then(Value::as_str);
    if validation == Some("url") {
        let message = if issue.get("message").and_then(Value::as_str) == Some("Invalid url") {
            "Invalid URL".to_string()
        } else {
            read_runtime_issue_message(issue)
        };
        return Some(create_invalid_format_issue("url", &message, path, None).into());
    }
    if validation != Some("regex") {
        return None;
    }

    let schema_node = read_schema_at_path(input_schema, path);
    let pattern = schema_node
        .and_then(|schema_node| schema_node.get("pattern"))
        .and_then(Value::as_str)
        .map(|pattern| format!("/{pattern}/"));
    let message = match &pattern {
        Some(pattern) if issue.get("message").and_then(Value::as_str) == Some("Invalid") => {
            format!("Invalid string: must match pattern {pattern}")
        }
        _ => read_runtime_issue_message(issue),
    };
    Some(
        create_invalid_format_issue(
            "regex",
            &message,
            path,
            Some(CreateInvalidFormatIssueOptions {
                origin: Some(ToolInputInvalidFormatIssueOrigin::String),
                pattern,
            }),
        )
        .into(),
    )
}

fn is_provider_only_structural_issue(
    issue: &ToolInputValidationIssue,
    input_schema: &JsonSchema,
) -> bool {
    if matches!(issue, ToolInputValidationIssue::UnrecognizedKeys(_)) {
        return true;
    }
    if !is_missing_type_issue(issue) {
        return false;
    }
    let schema_node = read_schema_at_path(input_schema, issue.path());
    schema_node.is_none_or(|schema_node| !schema_node.contains_key("default"))
}

fn is_missing_type_issue(issue: &ToolInputValidationIssue) -> bool {
    matches!(issue, ToolInputValidationIssue::InvalidType(_))
        && issue.message().contains("received undefined")
}

fn read_runtime_issue_origin(
    issue: &RuntimeInputValidationIssue,
) -> Option<ToolInputTooSmallIssueOrigin> {
    match issue.get("type").and_then(Value::as_str) {
        Some("array") => Some(ToolInputTooSmallIssueOrigin::Array),
        Some("number") => Some(ToolInputTooSmallIssueOrigin::Number),
        Some("string") => Some(ToolInputTooSmallIssueOrigin::String),
        _ => None,
    }
}

fn read_runtime_issue_message(issue: &RuntimeInputValidationIssue) -> String {
    issue
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("Invalid input")
        .to_string()
}

fn read_runtime_issue_path(issue: &RuntimeInputValidationIssue) -> Option<ToolInputValidationPath> {
    let segments = issue.get("path")?.as_array()?;
    segments
        .iter()
        .map(|segment| match segment {
            Value::String(key) => Some(ToolInputValidationPathSegment::Key(key.clone())),
            Value::Number(number) => number
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .map(ToolInputValidationPathSegment::Index),
            _ => None,
        })
        .collect()
}

fn normalize_runtime_issue_code(code: Option<&Value>) -> Option<&str> {
    let code = code?.as_str()?;
    if code == "invalid_enum_value" || code == "invalid_literal" {
        return Some("invalid_value");
    }
    if code == "invalid_string" {
        return Some("invalid_format");
    }
    Some(code)
}

fn same_validation_path(
    left: &[ToolInputValidationPathSegment],
    right: &[ToolInputValidationPathSegment],
) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .enumerate()
            .all(|(index, segment)| *segment == right[index])
}

fn tool_input_issue_identity(issue: &ToolInputValidationIssue) -> String {
    let path = Value::Array(
        issue
            .path()
            .iter()
            .map(|segment| match segment {
                ToolInputValidationPathSegment::Key(key) => Value::String(key.clone()),
                ToolInputValidationPathSegment::Index(index) => Value::from(*index),
            })
            .collect(),
    );
    format!("{}:{}:{}", issue.code(), to_string(&path), issue.message())
}

fn read_schema_at_path<'a>(
    schema: &'a JsonSchema,
    path: &[ToolInputValidationPathSegment],
) -> Option<&'a Map<String, Value>> {
    let mut current = schema;
    for segment in path {
        let next = match segment {
            ToolInputValidationPathSegment::Index(_) => current.get("items"),
            ToolInputValidationPathSegment::Key(key) => {
                let properties = current.get("properties")?.as_object()?;
                properties.get(key)
            }
        };
        current = next?.as_object()?;
    }
    Some(current)
}

fn format_validation_path(path: &[ToolInputValidationPathSegment]) -> String {
    if path.is_empty() {
        return String::new();
    }
    path.iter()
        .enumerate()
        .fold(String::new(), |formatted, (index, segment)| match segment {
            ToolInputValidationPathSegment::Index(position) => {
                format!("{formatted}[{position}]")
            }
            ToolInputValidationPathSegment::Key(key) => {
                if index == 0 {
                    key.clone()
                } else {
                    format!("{formatted}.{key}")
                }
            }
        })
}

/// `message.match(/received (\w+)/)?.[1]`: the word after the first `received ` that is
/// followed by at least one ASCII word character.
fn received_word(message: &str) -> Option<&str> {
    const NEEDLE: &str = "received ";
    let mut start = 0;
    while let Some(found) = message[start..].find(NEEDLE) {
        let word_start = start + found + NEEDLE.len();
        let word_len = message[word_start..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        if word_len > 0 {
            return Some(&message[word_start..word_start + word_len]);
        }
        start += found + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tool::handlers::ask_user_question::ask_user_question_tool_entry;
    use crate::tool::handlers::bash::bash_tool_entry;
    use crate::tool::handlers::glob::glob_tool_entry;
    use crate::tool::handlers::plan_mode::exit_plan_mode_tool_entry;
    use crate::tool::handlers::read::read_tool_entry;
    use crate::tool::handlers::skill::skill_tool_entry;
    use crate::tool::handlers::todo::todo_write_tool_entry;
    use crate::tool::input_normalization::{
        PrepareInitialToolExecutionInputOptions, prepare_initial_tool_execution_input,
    };
    use crate::tool::json_schema::validate_json_schema_value;
    use crate::tool::tool_input_validation_issues::{
        create_invalid_type_issue, create_invalid_value_issue,
    };

    fn schema(value: Value) -> JsonSchema {
        value
            .as_object()
            .cloned()
            .expect("a test schema is an object")
    }

    fn issues(value: Value) -> Vec<ToolInputValidationIssue> {
        serde_json::from_value(value).expect("a test issue list parses")
    }

    fn runtime(value: Value) -> Vec<RuntimeInputValidationIssue> {
        serde_json::from_value(value).expect("a test runtime issue list parses")
    }

    /// The original's `{ inputSchema, metadata: { name } } as ToolEntry`.
    fn entry_with(input_schema: Value, name: &str) -> ToolEntry {
        let mut entry = glob_tool_entry();
        entry.declaration.input_schema = schema(input_schema);
        entry.metadata.name = name.to_string();
        entry
    }

    fn validation_entry(name: &str) -> ToolEntry {
        entry_with(
            json!({
                "additionalProperties": false,
                "properties": { "value": { "type": "string" } },
                "required": ["value"],
                "type": "object",
            }),
            name,
        )
    }

    /// `validateInitialModelToolInput` + `createErrorResult(...).modelContent` of the original.
    fn initial_content(entry: &ToolEntry, input: Value, prepare: bool) -> String {
        let (input, runtime_issues) = if prepare {
            let prepared =
                prepare_initial_tool_execution_input(PrepareInitialToolExecutionInputOptions {
                    entry,
                    input,
                    logger: None,
                });
            (prepared.input, prepared.runtime_validation_issues)
        } else {
            (input, None)
        };
        let validation = validate_json_schema_value(&input, Some(&entry.declaration.input_schema));
        assert!(!validation.valid, "the input must fail its schema");
        create_initial_input_validation_model_content(
            entry,
            &validation.issues,
            runtime_issues.as_deref(),
        )
    }

    // tests/tool-input-validation-error.test.ts, "tool input validation provider content"
    #[test]
    fn formats_missing_unexpected_and_wrong_type_issues_in_the_required_order() {
        let validation = validate_json_schema_value(
            &json!({
                "extraOne": true,
                "extraTwo": false,
                "items": [{ "count": "bad", "nestedExtra": true }],
            }),
            Some(&schema(json!({
                "additionalProperties": false,
                "properties": {
                    "missingValue": { "type": "string" },
                    "otherMissing": { "type": "boolean" },
                    "items": {
                        "items": {
                            "additionalProperties": false,
                            "properties": { "count": { "type": "integer" } },
                            "required": ["count"],
                            "type": "object",
                        },
                        "type": "array",
                    },
                },
                "required": ["missingValue", "otherMissing", "items"],
                "type": "object",
            }))),
        );
        assert!(!validation.valid);
        assert_eq!(
            format_tool_input_validation_error("ValidationTool", &validation.issues),
            [
                "ValidationTool failed due to the following issues:",
                "The required parameter `missingValue` is missing",
                "The required parameter `otherMissing` is missing",
                "An unexpected parameter `nestedExtra` was provided",
                "An unexpected parameter `extraOne` was provided",
                "An unexpected parameter `extraTwo` was provided",
                "The parameter `items[0].count` type is expected as `number` but provided as \
                 `string`",
            ]
            .join("\n")
        );
    }

    #[test]
    fn uses_empty_paths_and_unknown_when_the_received_type_cannot_be_extracted() {
        assert_eq!(
            format_tool_input_validation_error(
                "RootTool",
                &issues(json!([{
                    "expected": "string",
                    "code": "invalid_type",
                    "path": [],
                    "message": "custom type mismatch",
                }])),
            ),
            [
                "RootTool failed due to the following issue:",
                "The parameter `` type is expected as `string` but provided as `unknown`",
            ]
            .join("\n")
        );
    }

    #[test]
    fn omits_unrecognized_issue_kinds_when_a_recognized_issue_exists() {
        assert_eq!(
            format_tool_input_validation_error(
                "MixedTool",
                &issues(json!([
                    {
                        "code": "invalid_value",
                        "values": ["fast", "safe"],
                        "path": ["mode"],
                        "message": "Invalid option: expected one of \"fast\"|\"safe\"",
                    },
                    {
                        "expected": "string",
                        "code": "invalid_type",
                        "path": ["name"],
                        "message": "Invalid input: expected string, received undefined",
                    },
                ])),
            ),
            [
                "MixedTool failed due to the following issue:",
                "The required parameter `name` is missing",
            ]
            .join("\n")
        );
    }

    #[test]
    fn serializes_every_non_parameter_issue_with_source_compatible_messages_and_layout() {
        let validation = validate_json_schema_value(
            &json!({
                "choice": true,
                "count": 0,
                "label": "",
                "list": [],
                "literal": "wrong",
                "mode": "other",
            }),
            Some(&schema(json!({
                "additionalProperties": false,
                "properties": {
                    "mode": { "enum": ["fast", "safe"] },
                    "label": { "type": "string", "minLength": 3 },
                    "count": { "type": "number", "minimum": 1 },
                    "list": { "type": "array", "minItems": 1 },
                    "literal": { "const": "fixed" },
                    "choice": { "oneOf": [{ "type": "string" }, { "type": "number" }] },
                },
                "required": ["mode", "label", "count", "list", "literal", "choice"],
                "type": "object",
            }))),
        );
        assert!(!validation.valid);
        assert_eq!(
            format_tool_input_validation_error("ConstraintTool", &validation.issues),
            r#"[
  {
    "code": "invalid_value",
    "values": [
      "fast",
      "safe"
    ],
    "path": [
      "mode"
    ],
    "message": "Invalid option: expected one of \"fast\"|\"safe\""
  },
  {
    "origin": "string",
    "code": "too_small",
    "minimum": 3,
    "inclusive": true,
    "path": [
      "label"
    ],
    "message": "Too small: expected string to have >=3 characters"
  },
  {
    "origin": "number",
    "code": "too_small",
    "minimum": 1,
    "inclusive": true,
    "path": [
      "count"
    ],
    "message": "Too small: expected number to be >=1"
  },
  {
    "origin": "array",
    "code": "too_small",
    "minimum": 1,
    "inclusive": true,
    "path": [
      "list"
    ],
    "message": "Too small: expected array to have >=1 items"
  },
  {
    "code": "invalid_value",
    "values": [
      "fixed"
    ],
    "path": [
      "literal"
    ],
    "message": "Invalid input: expected \"fixed\""
  },
  {
    "code": "invalid_union",
    "errors": [
      [
        {
          "expected": "string",
          "code": "invalid_type",
          "path": [],
          "message": "Invalid input: expected string, received boolean"
        }
      ],
      [
        {
          "expected": "number",
          "code": "invalid_type",
          "path": [],
          "message": "Invalid input: expected number, received boolean"
        }
      ]
    ],
    "path": [
      "choice"
    ],
    "message": "Invalid input"
  }
]"#
        );
    }

    #[test]
    fn keeps_normalized_enum_type_mismatches_on_the_invalid_value_json_fallback() {
        let validation = validate_json_schema_value(
            &json!({ "mode": 7 }),
            Some(&schema(json!({
                "additionalProperties": false,
                "properties": { "mode": { "type": "string", "enum": ["fast", "safe"] } },
                "required": ["mode"],
                "type": "object",
            }))),
        );
        assert_eq!(
            format_tool_input_validation_error("EnumTool", &validation.issues),
            r#"[
  {
    "code": "invalid_value",
    "values": [
      "fast",
      "safe"
    ],
    "path": [
      "mode"
    ],
    "message": "Invalid option: expected one of \"fast\"|\"safe\""
  }
]"#
        );
    }

    #[test]
    fn preserves_schema_property_order_across_present_constraints_and_missing_enums() {
        let validation = validate_json_schema_value(
            &json!({ "todos": [{ "content": "", "priority": "high" }] }),
            Some(&schema(json!({
                "additionalProperties": false,
                "properties": {
                    "todos": {
                        "items": {
                            "additionalProperties": false,
                            "properties": {
                                "content": { "type": "string", "minLength": 1 },
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "completed"],
                                },
                                "priority": {
                                    "type": "string",
                                    "enum": ["high", "medium", "low"],
                                },
                            },
                            "required": ["content", "status", "priority"],
                            "type": "object",
                        },
                        "type": "array",
                    },
                },
                "required": ["todos"],
                "type": "object",
            }))),
        );
        assert_eq!(
            format_tool_input_validation_error("TodoWrite", &validation.issues),
            r#"[
  {
    "origin": "string",
    "code": "too_small",
    "minimum": 1,
    "inclusive": true,
    "path": [
      "todos",
      0,
      "content"
    ],
    "message": "Too small: expected string to have >=1 characters"
  },
  {
    "code": "invalid_value",
    "values": [
      "pending",
      "in_progress",
      "completed"
    ],
    "path": [
      "todos",
      0,
      "status"
    ],
    "message": "Invalid option: expected one of \"pending\"|\"in_progress\"|\"completed\""
  }
]"#
        );
    }

    #[test]
    fn attaches_exact_model_content_to_initial_model_input_validation() {
        let expected = [
            "<tool_use_error>InputValidationError: ValidationTool failed due to the following \
             issue:",
            "The required parameter `value` is missing</tool_use_error>",
        ]
        .join("\n");
        assert_eq!(
            initial_content(&validation_entry("ValidationTool"), json!({}), false),
            expected
        );
        // "lets initial validation content take precedence over the Edit execution wrapper":
        // the content of an `Edit` entry is the same text under its name.
        assert_eq!(
            initial_content(&validation_entry("Edit"), json!({}), false),
            expected.replace("ValidationTool", "Edit")
        );
    }

    #[test]
    fn keeps_every_provider_issue_when_internal_diagnostics_exceed_their_limit() {
        let required: Vec<String> = (0..25).map(|index| format!("value{index}")).collect();
        let properties: Map<String, Value> = required
            .iter()
            .map(|name| (name.clone(), json!({ "type": "string" })))
            .collect();
        let entry = entry_with(
            json!({
                "additionalProperties": false,
                "properties": properties,
                "required": required,
                "type": "object",
            }),
            "CompleteValidationTool",
        );
        let content = initial_content(&entry, json!({}), false);
        assert_eq!(content.matches("The required parameter").count(), 25);
        assert!(content.contains("The required parameter `value24` is missing"));
    }

    // tests/tool-input-validation-error.test.ts, "production runtime schema validation issues"
    fn valid_question(index: usize) -> Value {
        json!({
            "header": format!("Q{index}"),
            "multiSelect": false,
            "options": [
                { "description": "First choice", "label": "First" },
                { "description": "Second choice", "label": "Second" },
            ],
            "question": format!("Question {index}?"),
        })
    }

    #[test]
    fn does_not_report_a_defaulted_field_when_another_ask_user_question_constraint_fails() {
        let content = initial_content(
            &ask_user_question_tool_entry(),
            json!({
                "questions": [{ "header": "Choice", "options": [], "question": "Which option?" }],
            }),
            true,
        );
        assert!(content.contains("\"code\": \"too_small\""), "{content}");
        assert!(
            content
                .contains("\"path\": [\n      \"questions\",\n      0,\n      \"options\"\n    ]"),
            "{content}"
        );
        assert!(!content.contains("multiSelect"), "{content}");
    }

    #[test]
    fn places_nested_item_constraints_before_outer_array_constraints() {
        let mut questions: Vec<Value> = (0..5).map(valid_question).collect();
        questions[0]["options"] = json!([]);
        let content = initial_content(
            &ask_user_question_tool_entry(),
            json!({ "questions": questions }),
            true,
        );
        let nested_issue = content
            .find("\"path\": [\n      \"questions\",\n      0,\n      \"options\"\n    ]")
            .expect("the nested issue is there");
        let outer_issue = content
            .find("\"path\": [\n      \"questions\"\n    ]")
            .expect("the outer issue is there");
        assert!(outer_issue > nested_issue, "{content}");
    }

    #[test]
    fn keeps_runtime_custom_issues_instead_of_reconstructing_a_default_field_error() {
        let mut question = valid_question(0);
        question
            .as_object_mut()
            .expect("a question is an object")
            .remove("multiSelect");
        let content = initial_content(
            &ask_user_question_tool_entry(),
            json!({ "questions": [question.clone(), question] }),
            true,
        );
        assert_eq!(
            content,
            r#"<tool_use_error>InputValidationError: [
  {
    "code": "custom",
    "path": [
      "questions"
    ],
    "message": "Question texts must be unique"
  }
]</tool_use_error>"#
        );
    }

    #[test]
    fn does_not_report_fields_accepted_by_runtime_preprocessing_when_a_sibling_fails() {
        assert_eq!(
            initial_content(
                &bash_tool_entry(),
                json!({ "command": 1, "run_in_background": "true", "timeout": "10" }),
                true,
            ),
            [
                "<tool_use_error>InputValidationError: Bash failed due to the following issue:",
                "The parameter `command` type is expected as `string` but provided as \
                 `number`</tool_use_error>",
            ]
            .join("\n")
        );
    }

    #[test]
    fn keeps_provider_only_structural_issues() {
        let cases = [
            (
                skill_tool_entry(),
                json!({ "args": 1, "name": "existing-skill" }),
                vec![
                    "The required parameter `skill` is missing",
                    "An unexpected parameter `name` was provided",
                    "The parameter `args` type is expected as `string` but provided as `number`",
                ],
            ),
            (
                read_tool_entry(),
                json!({ "file_path": 1, "pages": "1" }),
                vec![
                    "An unexpected parameter `pages` was provided",
                    "The parameter `file_path` type is expected as `string` but provided as \
                     `number`",
                ],
            ),
        ];
        for (entry, input, expected) in cases {
            let content = initial_content(&entry, input, true);
            for line in expected {
                assert!(
                    content.contains(line),
                    "{}: {line}\n{content}",
                    entry.metadata.name
                );
            }
        }
    }

    #[test]
    fn keeps_a_single_invalid_value_issue_for_production_enum_schemas() {
        let content = initial_content(
            &todo_write_tool_entry(),
            json!({
                "todos": [{ "content": "Check result", "priority": "urgent", "status": "pending" }],
            }),
            true,
        );
        assert_eq!(
            content.matches("\"code\": \"invalid_value\"").count(),
            1,
            "{content}"
        );
        assert!(!content.contains("\"code\": \"invalid_type\""), "{content}");
    }

    #[test]
    fn keeps_a_field_refinement_before_a_later_enum_issue() {
        assert_eq!(
            initial_content(
                &exit_plan_mode_tool_entry(),
                json!({ "allowedPrompts": [{ "prompt": "", "tool": "bad" }], "plan": "   " }),
                true,
            ),
            r#"<tool_use_error>InputValidationError: [
  {
    "code": "custom",
    "path": [
      "plan"
    ],
    "message": "String must contain at least 1 character(s)"
  },
  {
    "code": "invalid_value",
    "values": [
      "Bash"
    ],
    "path": [
      "allowedPrompts",
      0,
      "tool"
    ],
    "message": "Invalid input: expected \"Bash\""
  }
]</tool_use_error>"#
        );
    }

    // Each row: the original's `createInitialInputValidationModelContent` for an entry
    // `{ inputSchema, metadata: { name } }` and the given issue lists (lanes/t8/step5_probe.ts).
    #[test]
    fn projections_equal_the_original_byte_for_byte() {
        let pattern_schema = json!({ "type": "object", "properties": { "p": { "type": "string", "pattern": "^a+$" } } });
        let too_small_s = json!([create_too_small_issue(
            ToolInputTooSmallIssueOrigin::String,
            3.0,
            &[ToolInputValidationPathSegment::Key("s".to_string())],
            None,
        )]);
        let missing_d_and_small_n = json!([
            create_invalid_type_issue(
                None,
                &json!("string"),
                &[ToolInputValidationPathSegment::Key("d".to_string())],
            ),
            create_too_small_issue(
                ToolInputTooSmallIssueOrigin::Number,
                1.0,
                &[ToolInputValidationPathSegment::Key("n".to_string())],
                None,
            ),
        ]);
        let small_n_runtime = json!([{
            "code": "too_small", "type": "number", "minimum": 1, "inclusive": true,
            "path": ["n"], "message": "small",
        }]);
        let custom_a = json!([{ "code": "custom", "path": ["a"], "message": "c" }]);
        let cases = [
            (
                "json_only",
                json!({}),
                "T",
                custom_a.clone(),
                None,
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"a\"\n    ],\n    \"message\": \"c\"\n  }\n]</tool_use_error>",
            ),
            (
                "json_only_empty_runtime",
                json!({}),
                "T",
                custom_a,
                Some(json!([])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"a\"\n    ],\n    \"message\": \"c\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_url",
                json!({}),
                "T",
                json!([]),
                Some(
                    json!([{ "code": "invalid_string", "validation": "url", "path": ["u"], "message": "Invalid url" }]),
                ),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"invalid_format\",\n    \"format\": \"url\",\n    \"path\": [\n      \"u\"\n    ],\n    \"message\": \"Invalid URL\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_url_other_message",
                json!({}),
                "T",
                json!([]),
                Some(
                    json!([{ "code": "invalid_string", "validation": "url", "path": ["u"], "message": "bad" }]),
                ),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"invalid_format\",\n    \"format\": \"url\",\n    \"path\": [\n      \"u\"\n    ],\n    \"message\": \"bad\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_regex",
                pattern_schema,
                "T",
                json!([]),
                Some(
                    json!([{ "code": "invalid_string", "validation": "regex", "path": ["p"], "message": "Invalid" }]),
                ),
                "<tool_use_error>InputValidationError: [\n  {\n    \"origin\": \"string\",\n    \"code\": \"invalid_format\",\n    \"format\": \"regex\",\n    \"pattern\": \"/^a+$/\",\n    \"path\": [\n      \"p\"\n    ],\n    \"message\": \"Invalid string: must match pattern /^a+$/\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_regex_no_pattern",
                json!({}),
                "T",
                json!([]),
                Some(
                    json!([{ "code": "invalid_string", "validation": "regex", "path": ["p"], "message": "Invalid" }]),
                ),
                "<tool_use_error>InputValidationError: [\n  {\n    \"origin\": \"string\",\n    \"code\": \"invalid_format\",\n    \"format\": \"regex\",\n    \"path\": [\n      \"p\"\n    ],\n    \"message\": \"Invalid\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_other_string",
                json!({}),
                "T",
                json!([]),
                Some(
                    json!([{ "code": "invalid_string", "validation": "email", "path": ["p"], "message": "Invalid" }]),
                ),
                "<tool_use_error>InputValidationError: []</tool_use_error>",
            ),
            (
                "runtime_reorder",
                json!({}),
                "T",
                json!([]),
                Some(json!([
                    { "code": "too_big", "type": "array", "maximum": 1, "inclusive": true, "exact": false, "path": ["l"], "message": "x" },
                    { "code": "custom", "path": ["l", 0], "message": "bad item" },
                    { "code": "too_small", "type": "string", "minimum": 2, "inclusive": false, "exact": true, "path": ["s"], "message": "y" },
                ])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"l\",\n      0\n    ],\n    \"message\": \"bad item\"\n  },\n  {\n    \"origin\": \"array\",\n    \"code\": \"too_big\",\n    \"maximum\": 1,\n    \"inclusive\": true,\n    \"path\": [\n      \"l\"\n    ],\n    \"message\": \"Too big: expected array to have <=1 items\"\n  },\n  {\n    \"origin\": \"string\",\n    \"code\": \"too_small\",\n    \"minimum\": 2,\n    \"inclusive\": false,\n    \"exact\": true,\n    \"path\": [\n      \"s\"\n    ],\n    \"message\": \"Too small: expected string to have >2 characters\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_union",
                json!({}),
                "T",
                json!([]),
                Some(json!([{
                    "code": "invalid_union",
                    "unionErrors": [
                        { "issues": [{ "code": "custom", "path": ["a"], "message": "m1" }, 5] },
                        { "issues": [{ "code": "custom", "path": ["b"] }] },
                        7,
                    ],
                    "path": [],
                    "message": "Invalid input",
                }])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"a\"\n    ],\n    \"message\": \"m1\"\n  },\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"b\"\n    ],\n    \"message\": \"Invalid input\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_matches_json",
                json!({}),
                "T",
                json!([create_invalid_value_issue(
                    &[json!("fast"), json!("safe")],
                    &[ToolInputValidationPathSegment::Key("mode".to_string())],
                )]),
                Some(
                    json!([{ "code": "invalid_enum_value", "path": ["mode"], "message": "Invalid enum" }]),
                ),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"invalid_value\",\n    \"values\": [\n      \"fast\",\n      \"safe\"\n    ],\n    \"path\": [\n      \"mode\"\n    ],\n    \"message\": \"Invalid option: expected one of \\\"fast\\\"|\\\"safe\\\"\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_missing_enum",
                json!({}),
                "T",
                json!([create_invalid_value_issue(
                    &[json!("fast")],
                    &[ToolInputValidationPathSegment::Key("mode".to_string())],
                )]),
                Some(
                    json!([{ "code": "invalid_type", "received": "undefined", "path": ["mode"], "message": "Required" }]),
                ),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"invalid_value\",\n    \"values\": [\n      \"fast\"\n    ],\n    \"path\": [\n      \"mode\"\n    ],\n    \"message\": \"Invalid input: expected \\\"fast\\\"\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_unmatched_json_dropped",
                json!({}),
                "T",
                too_small_s.clone(),
                Some(json!([{ "code": "custom", "path": ["x"], "message": "refined" }])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"x\"\n    ],\n    \"message\": \"refined\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_unreadable",
                json!({}),
                "T",
                too_small_s.clone(),
                Some(json!([{ "code": 5, "path": ["s"] }])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"origin\": \"string\",\n    \"code\": \"too_small\",\n    \"minimum\": 3,\n    \"inclusive\": true,\n    \"path\": [\n      \"s\"\n    ],\n    \"message\": \"Too small: expected string to have >=3 characters\"\n  }\n]</tool_use_error>",
            ),
            (
                "runtime_bad_path",
                json!({}),
                "T",
                too_small_s,
                Some(json!([{ "code": "custom", "path": ["s", true] }])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"origin\": \"string\",\n    \"code\": \"too_small\",\n    \"minimum\": 3,\n    \"inclusive\": true,\n    \"path\": [\n      \"s\"\n    ],\n    \"message\": \"Too small: expected string to have >=3 characters\"\n  }\n]</tool_use_error>",
            ),
            (
                "provider_only_default",
                json!({ "type": "object", "properties": { "d": { "type": "string", "default": "x" } } }),
                "T",
                missing_d_and_small_n.clone(),
                Some(small_n_runtime.clone()),
                "<tool_use_error>InputValidationError: [\n  {\n    \"origin\": \"number\",\n    \"code\": \"too_small\",\n    \"minimum\": 1,\n    \"inclusive\": true,\n    \"path\": [\n      \"n\"\n    ],\n    \"message\": \"Too small: expected number to be >=1\"\n  }\n]</tool_use_error>",
            ),
            (
                "provider_only_no_default",
                json!({ "type": "object", "properties": { "d": { "type": "string" } } }),
                "T",
                missing_d_and_small_n,
                Some(small_n_runtime),
                "<tool_use_error>InputValidationError: T failed due to the following issue:\nThe required parameter `d` is missing</tool_use_error>",
            ),
            (
                "duplicate_identity",
                json!({}),
                "T",
                json!([]),
                Some(json!([
                    { "code": "custom", "path": ["a"], "message": "m" },
                    { "code": "custom", "path": ["a"], "message": "m" },
                ])),
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"custom\",\n    \"path\": [\n      \"a\"\n    ],\n    \"message\": \"m\"\n  }\n]</tool_use_error>",
            ),
            (
                "wrong_type_regex",
                json!({}),
                "Tool",
                json!([{
                    "expected": "string", "code": "invalid_type", "path": ["a", 0, "b"],
                    "message": "x received  received number_1 y",
                }]),
                None,
                "<tool_use_error>InputValidationError: Tool failed due to the following issue:\nThe parameter `a[0].b` type is expected as `string` but provided as `number_1`</tool_use_error>",
            ),
        ];
        for (label, input_schema, name, json_issues, runtime_issues, expected) in cases {
            let entry = entry_with(input_schema, name);
            let runtime_issues = runtime_issues.map(runtime);
            let content = create_initial_input_validation_model_content(
                &entry,
                &issues(json_issues),
                runtime_issues.as_deref(),
            );
            assert_eq!(content, expected, "{label}");
        }
    }
}
