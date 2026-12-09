//! Port of `apps/zcode-cli/packages/core/src/tool/json-schema.ts` (337 lines): the minimal JSON
//! Schema validator at the tool contract boundaries (`oneOf`, `const`, `enum`, `type`, string
//! lengths, number bounds, array items and lengths, object properties, `required`,
//! `additionalProperties: false`), with the legacy error texts and the provider-visible issues.
//!
//! Differences from the original:
//! - `value: unknown` is `Option<&Value>` inside the validator (`None` is `undefined`, the value
//!   of a missing property); the public entry takes the JSON value itself.
//! - `Object.is` is [`object_is`]: an input value is never the same object as a schema's
//!   `const` or `enum` member, so an object or array never matches (as in the original), and
//!   primitives compare by value (numbers as `f64`, `-0` apart from `0`).
//! - A JSON object has no prototype chain: `key in value` is `contains_key` (the original would
//!   also see `Object.prototype` names such as `constructor` as present).
//! - Object keys are walked in JavaScript order (`zc_json::stringify::js_entries`: array-index
//!   keys first), as `Object.entries` / `Object.keys` do.
//! - `isRecord` is `Value::as_object`; the recursion follows the schema's depth (a tool's
//!   declared schema), not the input's.
//!
//! The tests are the original's `tests/json-schema.test.ts` and cases pinned by
//! `lanes/t8/step5_probe.ts`.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Map, Value};
use zc_contracts::model::index::JsonSchema;
use zc_json::number::{is_integer, to_js_string};
use zc_json::stringify::{js_entries, to_string};
use zc_json::utf16;

use super::tool_input_validation_issues::{
    ToolInputTooSmallIssueOrigin, ToolInputValidationPathSegment, create_invalid_type_issue,
    create_invalid_union_issue, create_invalid_value_issue, create_too_big_issue,
    create_too_small_issue, create_unrecognized_keys_issue, js_string,
};
pub use super::tool_input_validation_issues::{ToolInputValidationIssue, ToolInputValidationPath};

/// `JsonSchemaValidationResult`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JsonSchemaValidationResult {
    /// `valid`
    pub valid: bool,
    /// `errors`: the legacy diagnostics (`$.a is required`, ...).
    pub errors: Vec<String>,
    /// `issues`: the provider-visible issues.
    pub issues: Vec<ToolInputValidationIssue>,
}

/// `ValidationCollector`.
#[derive(Default)]
struct ValidationCollector {
    errors: Vec<String>,
    issues: Vec<ToolInputValidationIssue>,
}

/// `validateJsonSchemaValue`: `value` against `schema`; no schema or an empty one accepts all.
pub fn validate_json_schema_value(
    value: &Value,
    schema: Option<&JsonSchema>,
) -> JsonSchemaValidationResult {
    let Some(schema) = schema.filter(|schema| !schema.is_empty()) else {
        return JsonSchemaValidationResult {
            valid: true,
            errors: Vec::new(),
            issues: Vec::new(),
        };
    };

    let mut collector = ValidationCollector::default();
    validate_node(Some(value), schema, "$", &[], &mut collector);
    JsonSchemaValidationResult {
        valid: collector.errors.is_empty(),
        errors: collector.errors,
        issues: collector.issues,
    }
}

fn validate_node(
    value: Option<&Value>,
    schema: &Map<String, Value>,
    display_path: &str,
    issue_path: &[ToolInputValidationPathSegment],
    collector: &mut ValidationCollector,
) {
    if let Some(one_of) = as_schema_array(schema.get("oneOf")) {
        let candidates: Vec<ValidationCollector> = one_of
            .into_iter()
            .map(|candidate| {
                let mut candidate_collector = ValidationCollector::default();
                validate_node(value, candidate, "$", &[], &mut candidate_collector);
                candidate_collector
            })
            .collect();
        let matches = candidates
            .iter()
            .filter(|candidate| candidate.errors.is_empty())
            .count();
        if matches != 1 {
            collector.errors.push(format!(
                "{display_path} must match exactly one oneOf schema, matched {matches}"
            ));
            collector.issues.push(
                create_invalid_union_issue(
                    candidates
                        .into_iter()
                        .map(|candidate| candidate.issues)
                        .collect(),
                    issue_path,
                )
                .into(),
            );
        }
        return;
    }

    let mut value_constraint_failed = false;
    if let Some(constant) = schema.get("const")
        && !object_is(value, constant)
    {
        collector
            .errors
            .push(format!("{display_path} must be {}", to_string(constant)));
        collector
            .issues
            .push(create_invalid_value_issue(std::slice::from_ref(constant), issue_path).into());
        value_constraint_failed = true;
    }

    let enum_values = schema.get("enum").and_then(Value::as_array);
    if let Some(enum_values) = enum_values
        && !enum_values.iter().any(|item| object_is(value, item))
    {
        collector.errors.push(format!(
            "{display_path} must be one of {}",
            enum_values
                .iter()
                .map(to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ));
        collector
            .issues
            .push(create_invalid_value_issue(enum_values, issue_path).into());
        value_constraint_failed = true;
    }

    if let Some(type_) = schema.get("type")
        && !matches_type(value, type_)
    {
        collector.errors.push(format!(
            "{display_path} must be {}",
            format_schema_type(type_)
        ));
        // A provider JSON Schema holds enum/const together with the derived type, but the
        // target validation yields only invalid_value when a value constraint failed; the legacy
        // errors stay, and the duplicate invalid_type would change the provider-visible
        // classification of the parameter error.
        if !value_constraint_failed {
            if let Value::Array(types) = type_ {
                collector.issues.push(
                    create_invalid_union_issue(
                        types
                            .iter()
                            .map(|candidate| {
                                vec![create_invalid_type_issue(value, candidate, &[]).into()]
                            })
                            .collect(),
                        issue_path,
                    )
                    .into(),
                );
            } else {
                collector
                    .issues
                    .push(create_invalid_type_issue(value, type_, issue_path).into());
            }
        }
        return;
    }

    if let Some(Value::String(text)) = value {
        validate_string(text, schema, display_path, issue_path, collector);
    }

    if let Some(number) = value.and_then(Value::as_f64) {
        validate_number(number, schema, display_path, issue_path, collector);
    }

    if let Some(Value::Array(items)) = value {
        validate_array(items, schema, display_path, issue_path, collector);
    }

    if let Some(Value::Object(record)) = value {
        validate_object(record, schema, display_path, issue_path, collector);
    }
}

fn validate_object(
    value: &Map<String, Value>,
    schema: &Map<String, Value>,
    display_path: &str,
    issue_path: &[ToolInputValidationPathSegment],
    collector: &mut ValidationCollector,
) {
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let no_properties = Map::new();
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&no_properties);
    let required_set: HashSet<&str> = required.iter().copied().collect();
    for key in &required {
        if !value.contains_key(*key) {
            collector
                .errors
                .push(format!("{display_path}.{key} is required"));
        }
    }

    for (key, property_schema) in js_entries(properties) {
        if !value.contains_key(key) {
            if required_set.contains(key.as_str()) {
                // The parameter fallback serializes the issues as they are; like the schema
                // parser they must follow the order of `properties`, and must not move every
                // required problem ahead of the constraint problems of present fields.
                collector.issues.extend(create_missing_property_issues(
                    property_schema.as_object(),
                    child_path(issue_path, ToolInputValidationPathSegment::Key(key.clone())),
                ));
            }
            continue;
        }
        let Some(property_schema) = property_schema.as_object() else {
            continue;
        };
        validate_node(
            value.get(key),
            property_schema,
            &format!("{display_path}.{key}"),
            &child_path(issue_path, ToolInputValidationPathSegment::Key(key.clone())),
            collector,
        );
    }

    for key in &required {
        if properties.contains_key(*key) {
            continue;
        }
        if !value.contains_key(*key) {
            collector.issues.push(
                create_invalid_type_issue(
                    None,
                    &Value::String("unknown".to_string()),
                    &child_path(
                        issue_path,
                        ToolInputValidationPathSegment::Key((*key).to_string()),
                    ),
                )
                .into(),
            );
        }
    }

    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
        let allowed: HashSet<&str> = properties.keys().map(String::as_str).collect();
        let mut unexpected_keys: Vec<String> = Vec::new();
        for (key, _) in js_entries(value) {
            if !allowed.contains(key.as_str()) {
                collector
                    .errors
                    .push(format!("{display_path}.{key} is not allowed"));
                unexpected_keys.push(key.clone());
            }
        }
        if !unexpected_keys.is_empty() {
            collector
                .issues
                .push(create_unrecognized_keys_issue(&unexpected_keys, issue_path).into());
        }
    }
}

fn validate_array(
    value: &[Value],
    schema: &Map<String, Value>,
    display_path: &str,
    issue_path: &[ToolInputValidationPathSegment],
    collector: &mut ValidationCollector,
) {
    let length = value.len() as f64;
    let mut minimum_issue: Option<ToolInputValidationIssue> = None;
    if let Some(min_items) = schema.get("minItems").and_then(Value::as_f64)
        && length < min_items
    {
        collector.errors.push(format!(
            "{display_path} must contain at least {} items",
            to_js_string(min_items)
        ));
        minimum_issue = Some(
            create_too_small_issue(
                ToolInputTooSmallIssueOrigin::Array,
                min_items,
                issue_path,
                None,
            )
            .into(),
        );
    }
    let mut maximum_issue: Option<ToolInputValidationIssue> = None;
    if let Some(max_items) = schema.get("maxItems").and_then(Value::as_f64)
        && length > max_items
    {
        collector.errors.push(format!(
            "{display_path} must contain at most {} items",
            to_js_string(max_items)
        ));
        maximum_issue = Some(
            create_too_big_issue(
                ToolInputTooSmallIssueOrigin::Array,
                max_items,
                issue_path,
                None,
            )
            .into(),
        );
    }

    if let Some(items) = schema.get("items").and_then(Value::as_object) {
        for (index, item) in value.iter().enumerate() {
            validate_node(
                Some(item),
                items,
                &format!("{display_path}[{index}]"),
                &child_path(issue_path, ToolInputValidationPathSegment::Index(index)),
                collector,
            );
        }
    }

    // The parser reports the element problems first, then the array's own length problems; the
    // legacy errors keep their order, only the provider-visible issues move, so that the UI and
    // log diagnostics do not change.
    if let Some(minimum_issue) = minimum_issue {
        collector.issues.push(minimum_issue);
    }
    if let Some(maximum_issue) = maximum_issue {
        collector.issues.push(maximum_issue);
    }
}

fn validate_string(
    value: &str,
    schema: &Map<String, Value>,
    display_path: &str,
    issue_path: &[ToolInputValidationPathSegment],
    collector: &mut ValidationCollector,
) {
    let length = utf16::len(value) as f64;
    if let Some(min_length) = schema.get("minLength").and_then(Value::as_f64)
        && length < min_length
    {
        collector.errors.push(format!(
            "{display_path} must be at least {} characters",
            to_js_string(min_length)
        ));
        collector.issues.push(
            create_too_small_issue(
                ToolInputTooSmallIssueOrigin::String,
                min_length,
                issue_path,
                None,
            )
            .into(),
        );
    }
    if let Some(max_length) = schema.get("maxLength").and_then(Value::as_f64)
        && length > max_length
    {
        collector.errors.push(format!(
            "{display_path} must be at most {} characters",
            to_js_string(max_length)
        ));
        collector.issues.push(
            create_too_big_issue(
                ToolInputTooSmallIssueOrigin::String,
                max_length,
                issue_path,
                None,
            )
            .into(),
        );
    }
}

fn validate_number(
    value: f64,
    schema: &Map<String, Value>,
    display_path: &str,
    issue_path: &[ToolInputValidationPathSegment],
    collector: &mut ValidationCollector,
) {
    if let Some(minimum) = schema.get("minimum").and_then(Value::as_f64)
        && value < minimum
    {
        collector.errors.push(format!(
            "{display_path} must be >= {}",
            to_js_string(minimum)
        ));
        collector.issues.push(
            create_too_small_issue(
                ToolInputTooSmallIssueOrigin::Number,
                minimum,
                issue_path,
                None,
            )
            .into(),
        );
    }
    if let Some(maximum) = schema.get("maximum").and_then(Value::as_f64)
        && value > maximum
    {
        collector.errors.push(format!(
            "{display_path} must be <= {}",
            to_js_string(maximum)
        ));
        collector.issues.push(
            create_too_big_issue(
                ToolInputTooSmallIssueOrigin::Number,
                maximum,
                issue_path,
                None,
            )
            .into(),
        );
    }
}

fn create_missing_property_issues(
    property_schema: Option<&Map<String, Value>>,
    path: ToolInputValidationPath,
) -> Vec<ToolInputValidationIssue> {
    if let Some(property_schema) = property_schema {
        let mut collector = ValidationCollector::default();
        validate_node(None, property_schema, "$", &path, &mut collector);
        if !collector.issues.is_empty() {
            return collector.issues;
        }
    }

    vec![
        create_invalid_type_issue(
            None,
            &Value::String(infer_schema_type(property_schema)),
            &path,
        )
        .into(),
    ]
}

fn infer_schema_type(schema: Option<&Map<String, Value>>) -> String {
    let Some(schema) = schema else {
        return "unknown".to_string();
    };
    if let Some(Value::String(type_)) = schema.get("type") {
        return type_.clone();
    }
    if schema.get("properties").is_some_and(Value::is_object)
        || schema.get("required").is_some_and(Value::is_array)
    {
        return "object".to_string();
    }
    if schema.get("items").is_some_and(Value::is_object) {
        return "array".to_string();
    }
    "unknown".to_string()
}

fn matches_type(value: Option<&Value>, type_: &Value) -> bool {
    if let Value::Array(types) = type_ {
        return types.iter().any(|item| matches_type(value, item));
    }

    match type_.as_str() {
        Some("array") => matches!(value, Some(Value::Array(_))),
        Some("boolean") => matches!(value, Some(Value::Bool(_))),
        Some("integer") => value.and_then(Value::as_f64).is_some_and(is_integer),
        Some("null") => matches!(value, Some(Value::Null)),
        Some("number") => value.and_then(Value::as_f64).is_some_and(f64::is_finite),
        Some("object") => matches!(value, Some(Value::Object(_))),
        Some("string") => matches!(value, Some(Value::String(_))),
        _ => true,
    }
}

fn as_schema_array(value: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    let items = value?.as_array()?;
    let schemas: Vec<&Map<String, Value>> = items.iter().filter_map(Value::as_object).collect();
    (schemas.len() == items.len()).then_some(schemas)
}

fn format_schema_type(type_: &Value) -> String {
    if let Value::Array(types) = type_ {
        return types.iter().map(js_string).collect::<Vec<_>>().join(" or ");
    }
    js_string(type_)
}

/// `Object.is(value, other)` for an input value and a schema value.
fn object_is(value: Option<&Value>, other: &Value) -> bool {
    match (value, other) {
        (Some(Value::Null), Value::Null) => true,
        (Some(Value::Bool(left)), Value::Bool(right)) => left == right,
        (Some(Value::String(left)), Value::String(right)) => left == right,
        (Some(Value::Number(left)), Value::Number(right)) => {
            match (left.as_f64(), right.as_f64()) {
                (Some(left), Some(right)) => {
                    left == right && left.is_sign_negative() == right.is_sign_negative()
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// `[...issuePath, segment]`.
fn child_path(
    issue_path: &[ToolInputValidationPathSegment],
    segment: ToolInputValidationPathSegment,
) -> ToolInputValidationPath {
    let mut path = issue_path.to_vec();
    path.push(segment);
    path
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn validate(value: Value, schema: Value) -> JsonSchemaValidationResult {
        let schema = schema.as_object().cloned();
        validate_json_schema_value(&value, schema.as_ref())
    }

    fn printed(value: &JsonSchemaValidationResult) -> String {
        zc_json::stringify::stringify(value).expect("a validation result always serializes")
    }

    fn issues_json(value: &JsonSchemaValidationResult) -> Value {
        serde_json::to_value(&value.issues).expect("issues always serialize")
    }

    // tests/json-schema.test.ts
    #[test]
    fn accepts_base64_only_video_message_blocks_and_rejects_url_fields() {
        let schema = zc_contracts::model::index::model_input_message_json_schema();
        let message = json!({
            "role": "user",
            "content": [
                {
                    "type": "video",
                    "mediaType": "video/mp4",
                    "dataUrl": "data:video/mp4;base64,dmlkZW8=",
                    "source": { "id": "video-1", "kind": "inline" },
                },
            ],
        });
        assert!(validate(message, schema.clone()).valid);
        let with_url = json!({
            "role": "user",
            "content": [
                {
                    "type": "video",
                    "mediaType": "video/mp4",
                    "dataUrl": "data:video/mp4;base64,dmlkZW8=",
                    "source": { "id": "video-1", "kind": "inline" },
                    "url": "https://example.test/video.mp4",
                },
            ],
        });
        assert!(!validate(with_url, schema).valid);
    }

    #[test]
    fn validates_object_properties_required_fields_and_additional_properties() {
        let schema = json!({
            "type": "object",
            "properties": {
                "status": { "enum": ["ok", "failed"] },
                "count": { "type": "integer", "minimum": 0 },
            },
            "required": ["status", "count"],
            "additionalProperties": false,
        });
        assert!(validate(json!({ "status": "ok", "count": 2 }), schema.clone()).valid);

        let invalid = validate(json!({ "status": "maybe", "extra": true }), schema);
        assert!(!invalid.valid);
        for expected in [
            "$.count is required",
            "$.status must be one of \"ok\", \"failed\"",
            "$.extra is not allowed",
        ] {
            assert!(
                invalid.errors.iter().any(|error| error == expected),
                "{expected}"
            );
        }
        assert_eq!(
            issues_json(&invalid),
            json!([
                {
                    "code": "invalid_value",
                    "values": ["ok", "failed"],
                    "path": ["status"],
                    "message": "Invalid option: expected one of \"ok\"|\"failed\"",
                },
                {
                    "expected": "number",
                    "code": "invalid_type",
                    "path": ["count"],
                    "message": "Invalid input: expected number, received undefined",
                },
                {
                    "code": "unrecognized_keys",
                    "keys": ["extra"],
                    "path": [],
                    "message": "Unrecognized key: \"extra\"",
                },
            ])
        );
    }

    #[test]
    fn validates_one_of_variants_and_array_item_schemas() {
        let schema = json!({
            "oneOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "values": { "type": "array", "items": { "type": "integer" } },
                    },
                    "required": ["values"],
                    "additionalProperties": false,
                },
            ],
        });
        assert!(validate(json!("plain"), schema.clone()).valid);
        assert!(validate(json!({ "values": [1, 2, 3] }), schema.clone()).valid);
        let invalid = validate(json!({ "values": [1, "bad"] }), schema);
        assert!(
            invalid
                .errors
                .iter()
                .any(|error| error == "$ must match exactly one oneOf schema, matched 0")
        );
        assert_eq!(
            issues_json(&invalid),
            json!([
                {
                    "code": "invalid_union",
                    "errors": [
                        [
                            {
                                "expected": "string",
                                "code": "invalid_type",
                                "path": [],
                                "message": "Invalid input: expected string, received object",
                            },
                        ],
                        [
                            {
                                "expected": "number",
                                "code": "invalid_type",
                                "path": ["values", 1],
                                "message": "Invalid input: expected number, received string",
                            },
                        ],
                    ],
                    "path": [],
                    "message": "Invalid input",
                },
            ])
        );
    }

    #[test]
    fn emits_source_compatible_integer_and_multi_type_issues() {
        assert_eq!(
            issues_json(&validate(json!(1.5), json!({ "type": "integer" }))),
            json!([
                {
                    "expected": "int",
                    "format": "safeint",
                    "code": "invalid_type",
                    "path": [],
                    "message": "Invalid input: expected int, received number",
                },
            ])
        );
        assert_eq!(
            issues_json(&validate(
                json!(true),
                json!({ "type": ["string", "number"] })
            )),
            json!([
                {
                    "code": "invalid_union",
                    "errors": [
                        [
                            {
                                "expected": "string",
                                "code": "invalid_type",
                                "path": [],
                                "message": "Invalid input: expected string, received boolean",
                            },
                        ],
                        [
                            {
                                "expected": "number",
                                "code": "invalid_type",
                                "path": [],
                                "message": "Invalid input: expected number, received boolean",
                            },
                        ],
                    ],
                    "path": [],
                    "message": "Invalid input",
                },
            ])
        );
    }

    #[test]
    fn does_not_duplicate_type_issues_after_enum_or_const_value_constraints_fail() {
        let invalid = validate(
            json!({ "mode": 7 }),
            json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["fast", "safe"] },
                    "literal": { "type": "string", "const": "fixed" },
                },
                "required": ["mode", "literal"],
                "additionalProperties": false,
            }),
        );
        assert_eq!(
            invalid.errors,
            [
                "$.literal is required",
                "$.mode must be one of \"fast\", \"safe\"",
                "$.mode must be string",
            ]
        );
        assert_eq!(
            issues_json(&invalid),
            json!([
                {
                    "code": "invalid_value",
                    "values": ["fast", "safe"],
                    "path": ["mode"],
                    "message": "Invalid option: expected one of \"fast\"|\"safe\"",
                },
                {
                    "code": "invalid_value",
                    "values": ["fixed"],
                    "path": ["literal"],
                    "message": "Invalid input: expected \"fixed\"",
                },
            ])
        );
    }

    #[test]
    fn emits_source_compatible_upper_bound_issues_for_every_supported_value_origin() {
        let invalid = validate(
            json!({ "count": 3, "label": "long", "values": [1, 2] }),
            json!({
                "type": "object",
                "properties": {
                    "count": { "type": "number", "maximum": 2 },
                    "label": { "type": "string", "maxLength": 3 },
                    "values": { "type": "array", "maxItems": 1 },
                },
                "required": ["count", "label", "values"],
                "additionalProperties": false,
            }),
        );
        assert_eq!(
            issues_json(&invalid),
            json!([
                {
                    "origin": "number",
                    "code": "too_big",
                    "maximum": 2,
                    "inclusive": true,
                    "path": ["count"],
                    "message": "Too big: expected number to be <=2",
                },
                {
                    "origin": "string",
                    "code": "too_big",
                    "maximum": 3,
                    "inclusive": true,
                    "path": ["label"],
                    "message": "Too big: expected string to have <=3 characters",
                },
                {
                    "origin": "array",
                    "code": "too_big",
                    "maximum": 1,
                    "inclusive": true,
                    "path": ["values"],
                    "message": "Too big: expected array to have <=1 items",
                },
            ])
        );
    }

    // Each row: what `JSON.stringify` printed for the original's result
    // (lanes/t8/step5_probe.ts). `None` is the original's `undefined` schema.
    #[test]
    fn validation_results_equal_the_original_byte_for_byte() {
        let emoji = "\u{1F600}";
        let cases = [
            (
                "no_schema",
                json!(1),
                None,
                r#"{"valid":true,"errors":[],"issues":[]}"#,
            ),
            (
                "empty_schema",
                json!(1),
                Some(json!({})),
                r#"{"valid":true,"errors":[],"issues":[]}"#,
            ),
            (
                "emoji_min_length",
                json!(emoji),
                Some(json!({ "type": "string", "minLength": 3 })),
                r#"{"valid":false,"errors":["$ must be at least 3 characters"],"issues":[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected string to have >=3 characters"}]}"#,
            ),
            (
                "emoji_max_length",
                json!(emoji),
                Some(json!({ "type": "string", "maxLength": 1 })),
                r#"{"valid":false,"errors":["$ must be at most 1 characters"],"issues":[{"origin":"string","code":"too_big","maximum":1,"inclusive":true,"path":[],"message":"Too big: expected string to have <=1 characters"}]}"#,
            ),
            (
                "const_object",
                json!({ "a": 1 }),
                Some(json!({ "const": { "a": 1 } })),
                r#"{"valid":false,"errors":["$ must be {\"a\":1}"],"issues":[{"code":"invalid_value","values":[{"a":1}],"path":[],"message":"Invalid input: expected [object Object]"}]}"#,
            ),
            (
                "const_number_ok",
                json!(2.0),
                Some(json!({ "const": 2 })),
                r#"{"valid":true,"errors":[],"issues":[]}"#,
            ),
            (
                "integer_big",
                json!(1e20),
                Some(json!({ "type": "integer" })),
                r#"{"valid":true,"errors":[],"issues":[]}"#,
            ),
            (
                "integer_or_null",
                json!(1.5),
                Some(json!({ "type": ["integer", "null"] })),
                r#"{"valid":false,"errors":["$ must be integer or null"],"issues":[{"code":"invalid_union","errors":[[{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}],[{"expected":"null","code":"invalid_type","path":[],"message":"Invalid input: expected null, received number"}]],"path":[],"message":"Invalid input"}]}"#,
            ),
            (
                "required_not_in_properties",
                json!({}),
                Some(json!({ "type": "object", "required": ["x", 3] })),
                r#"{"valid":false,"errors":["$.x is required"],"issues":[{"expected":"unknown","code":"invalid_type","path":["x"],"message":"Invalid input: expected unknown, received undefined"}]}"#,
            ),
            (
                "missing_oneof",
                json!({}),
                Some(json!({
                    "type": "object",
                    "properties": { "m": { "oneOf": [{ "type": "string" }, { "type": "number" }] } },
                    "required": ["m"],
                })),
                r#"{"valid":false,"errors":["$.m is required"],"issues":[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received undefined"}],[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received undefined"}]],"path":["m"],"message":"Invalid input"}]}"#,
            ),
            (
                "missing_infer",
                json!({}),
                Some(json!({
                    "type": "object",
                    "properties": {
                        "a": { "properties": {} },
                        "b": { "items": {} },
                        "c": {},
                        "d": { "required": [] },
                        "e": 5,
                    },
                    "required": ["a", "b", "c", "d", "e"],
                })),
                r#"{"valid":false,"errors":["$.a is required","$.b is required","$.c is required","$.d is required","$.e is required"],"issues":[{"expected":"object","code":"invalid_type","path":["a"],"message":"Invalid input: expected object, received undefined"},{"expected":"array","code":"invalid_type","path":["b"],"message":"Invalid input: expected array, received undefined"},{"expected":"unknown","code":"invalid_type","path":["c"],"message":"Invalid input: expected unknown, received undefined"},{"expected":"object","code":"invalid_type","path":["d"],"message":"Invalid input: expected object, received undefined"},{"expected":"unknown","code":"invalid_type","path":["e"],"message":"Invalid input: expected unknown, received undefined"}]}"#,
            ),
            (
                "key_order",
                json!({ "b": 1, "2": 1, "a": 1, "1": 1 }),
                Some(json!({ "type": "object", "properties": {}, "additionalProperties": false })),
                r#"{"valid":false,"errors":["$.1 is not allowed","$.2 is not allowed","$.b is not allowed","$.a is not allowed"],"issues":[{"code":"unrecognized_keys","keys":["1","2","b","a"],"path":[],"message":"Unrecognized keys: \"1\", \"2\", \"b\", \"a\""}]}"#,
            ),
            (
                "array_order",
                json!(["x"]),
                Some(json!({ "type": "array", "items": { "type": "number" }, "minItems": 2 })),
                r#"{"valid":false,"errors":["$ must contain at least 2 items","$[0] must be number"],"issues":[{"expected":"number","code":"invalid_type","path":[0],"message":"Invalid input: expected number, received string"},{"origin":"array","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected array to have >=2 items"}]}"#,
            ),
            (
                "oneof_two",
                json!(1),
                Some(json!({ "oneOf": [{ "type": "number" }, { "type": "integer" }] })),
                r#"{"valid":false,"errors":["$ must match exactly one oneOf schema, matched 2"],"issues":[{"code":"invalid_union","errors":[[],[]],"path":[],"message":"Invalid input"}]}"#,
            ),
            (
                "oneof_not_schemas",
                json!("a"),
                Some(json!({ "oneOf": [{ "type": "string" }, 5], "type": "number" })),
                r#"{"valid":false,"errors":["$ must be number"],"issues":[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received string"}]}"#,
            ),
            (
                "number_fraction_bounds",
                json!(0.05),
                Some(json!({ "type": "number", "minimum": 0.1, "maximum": 0.01 })),
                r#"{"valid":false,"errors":["$ must be >= 0.1","$ must be <= 0.01"],"issues":[{"origin":"number","code":"too_small","minimum":0.1,"inclusive":true,"path":[],"message":"Too small: expected number to be >=0.1"},{"origin":"number","code":"too_big","maximum":0.01,"inclusive":true,"path":[],"message":"Too big: expected number to be <=0.01"}]}"#,
            ),
            (
                "enum_numbers",
                json!(2.0),
                Some(json!({ "enum": [1, 2] })),
                r#"{"valid":true,"errors":[],"issues":[]}"#,
            ),
            (
                "enum_mixed_fail",
                json!("2"),
                Some(json!({ "enum": [1, null, true, "x"] })),
                r#"{"valid":false,"errors":["$ must be one of 1, null, true, \"x\""],"issues":[{"code":"invalid_value","values":[1,null,true,"x"],"path":[],"message":"Invalid option: expected one of 1|null|true|\"x\""}]}"#,
            ),
            (
                "type_object_null",
                json!(null),
                Some(json!({ "type": "object" })),
                r#"{"valid":false,"errors":["$ must be object"],"issues":[{"expected":"object","code":"invalid_type","path":[],"message":"Invalid input: expected object, received null"}]}"#,
            ),
            (
                "type_unknown_name",
                json!(1),
                Some(json!({ "type": "bogus" })),
                r#"{"valid":true,"errors":[],"issues":[]}"#,
            ),
            (
                "present_undefined_required_set",
                json!({ "a": null }),
                Some(json!({
                    "type": "object",
                    "properties": { "a": { "type": "string" } },
                    "required": ["a"],
                })),
                r#"{"valid":false,"errors":["$.a must be string"],"issues":[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received null"}]}"#,
            ),
            (
                "nested_path",
                json!({ "a": [{ "b": [true] }] }),
                Some(json!({
                    "type": "object",
                    "properties": {
                        "a": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "b": { "type": "array", "items": { "type": "string" } },
                                },
                            },
                        },
                    },
                })),
                r#"{"valid":false,"errors":["$.a[0].b[0] must be string"],"issues":[{"expected":"string","code":"invalid_type","path":["a",0,"b",0],"message":"Invalid input: expected string, received boolean"}]}"#,
            ),
            (
                "const_negative_zero",
                json!(-0.0),
                Some(json!({ "const": 0 })),
                r#"{"valid":false,"errors":["$ must be 0"],"issues":[{"code":"invalid_value","values":[0],"path":[],"message":"Invalid input: expected 0"}]}"#,
            ),
        ];
        for (label, value, schema, expected) in cases {
            let schema = schema.and_then(|schema| schema.as_object().cloned());
            let result = validate_json_schema_value(&value, schema.as_ref());
            assert_eq!(printed(&result), expected, "{label}");
        }
    }
}
