//! Port of `packages/shared/src/model-config.ts`: the data contract of model configuration
//! (properties, input / output formats, option specs), complete and sparse.
//!
//! Only the data contract crosses layers; provider behaviour classes and I/O never enter the
//! public schema.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use zc_option_map::compiler::compile_model_option_map;
use zc_option_map::types::ModelOptionName;
use zc_schema::schema::{array, boolean, number, object, string};
use zc_schema::{IssueSpec, Schema};

use crate::config_schema::sparse_shape;

fn option_map_schema(variable_name: ModelOptionName) -> Schema {
    string().min(1).super_refine(move |source, context| {
        if let Some(source) = source.as_str()
            && let Err(error) = compile_model_option_map(source, variable_name)
        {
            context.add_issue(IssueSpec::custom(error.to_string()));
        }
    })
}

/// A complete enum option spec (`reasoningLevel`).
pub fn complete_enum_option_spec_data_schema() -> Schema {
    object([
        // Ordered from the weakest to the strongest meaning; the first is the lowest public
        // level an auxiliary call may choose.
        (
            "values",
            array(string().refine(
                |value| {
                    value.as_str().is_some_and(|text| {
                        !text
                            .trim_matches(zc_json::number::is_js_whitespace)
                            .is_empty()
                    })
                },
                "reasoningLevel.values 必须是非空字符串",
            ))
            .min(1)
            .with_message("reasoningLevel.values 不能为空")
            .refine(
                |values| {
                    values.as_array().is_some_and(|items| {
                        let mut seen = HashSet::new();
                        items
                            .iter()
                            .all(|item| seen.insert(zc_json::stringify::to_string(item)))
                    })
                },
                "reasoningLevel.values 不能重复",
            )
            .readonly(),
        ),
        ("map", option_map_schema(ModelOptionName::ReasoningLevel)),
    ])
    .strict()
}

/// A complete limit option spec (`maxOutputTokens`).
pub fn complete_limit_option_spec_data_schema() -> Schema {
    object([
        ("max", number().int().positive()),
        ("map", option_map_schema(ModelOptionName::MaxOutputTokens)),
    ])
    .strict()
}

/// The sparse enum option spec.
pub fn enum_option_spec_data_schema() -> Schema {
    object(sparse_shape(
        complete_enum_option_spec_data_schema()
            .shape()
            .unwrap_or(&[])
            .iter()
            .cloned(),
    ))
    .strict()
}

/// The sparse limit option spec.
pub fn limit_option_spec_data_schema() -> Schema {
    object(sparse_shape(
        complete_limit_option_spec_data_schema()
            .shape()
            .unwrap_or(&[])
            .iter()
            .cloned(),
    ))
    .strict()
}

/// The complete input formats.
pub fn complete_model_input_format_data_schema() -> Schema {
    object([
        ("supportsText", boolean()),
        ("supportsImage", boolean()),
        ("supportsVideo", boolean()),
        ("supportsAudio", boolean()),
        ("supportsPdf", boolean()),
    ])
    .strict()
}

/// The complete output formats.
pub fn complete_model_output_format_data_schema() -> Schema {
    object([("supportsText", boolean())]).strict()
}

/// The sparse input formats.
pub fn model_input_format_data_schema() -> Schema {
    object(sparse_shape(
        complete_model_input_format_data_schema()
            .shape()
            .unwrap_or(&[])
            .iter()
            .cloned(),
    ))
    .strict()
}

/// The sparse output formats.
pub fn model_output_format_data_schema() -> Schema {
    object(sparse_shape(
        complete_model_output_format_data_schema()
            .shape()
            .unwrap_or(&[])
            .iter()
            .cloned(),
    ))
    .strict()
}

/// The complete model properties.
pub fn complete_model_properties_data_schema() -> Schema {
    object([
        ("requiresMfjsToolSchema", boolean()),
        ("contextWindow", number().int().positive()),
        ("inputFormat", complete_model_input_format_data_schema()),
        ("outputFormat", complete_model_output_format_data_schema()),
        ("supportsToolCall", boolean()),
        ("supportsJsonSchemaOutput", boolean()),
        ("supportsNativeWebSearch", boolean()),
        ("supportsMidConversationSystem", boolean()),
    ])
    .strict()
}

/// Replaces the fields named in `overrides` (keeping their position), like an object spread
/// over a sparse shape.
fn with_overrides(
    shape: Vec<(String, Schema)>,
    overrides: Vec<(&str, Schema)>,
) -> Vec<(String, Schema)> {
    let mut shape = shape;
    for (key, schema) in overrides {
        match shape.iter_mut().find(|(name, _)| name == key) {
            Some(entry) => entry.1 = schema,
            None => shape.push((key.to_owned(), schema)),
        }
    }
    shape
}

/// The sparse model properties.
pub fn model_properties_data_schema() -> Schema {
    object(with_overrides(
        sparse_shape(
            complete_model_properties_data_schema()
                .shape()
                .unwrap_or(&[])
                .iter()
                .cloned(),
        ),
        vec![
            (
                "inputFormat",
                model_input_format_data_schema().nullable().optional(),
            ),
            (
                "outputFormat",
                model_output_format_data_schema().nullable().optional(),
            ),
        ],
    ))
    .strict()
}

/// The complete option specs.
pub fn complete_model_option_specs_data_schema() -> Schema {
    object([
        ("reasoningLevel", complete_enum_option_spec_data_schema()),
        ("maxOutputTokens", complete_limit_option_spec_data_schema()),
    ])
    .strict()
}

/// The sparse option specs.
pub fn model_option_specs_data_schema() -> Schema {
    object(with_overrides(
        sparse_shape(
            complete_model_option_specs_data_schema()
                .shape()
                .unwrap_or(&[])
                .iter()
                .cloned(),
        ),
        vec![
            (
                "reasoningLevel",
                enum_option_spec_data_schema().nullable().optional(),
            ),
            (
                "maxOutputTokens",
                limit_option_spec_data_schema().nullable().optional(),
            ),
        ],
    ))
    .strict()
}

/// The complete model configuration.
pub fn complete_model_config_data_schema() -> Schema {
    object([
        ("enabled", boolean()),
        ("properties", complete_model_properties_data_schema()),
        ("optionSpecs", complete_model_option_specs_data_schema()),
    ])
    .strict()
}

/// The sparse model configuration.
pub fn model_config_data_schema() -> Schema {
    object(with_overrides(
        sparse_shape(
            complete_model_config_data_schema()
                .shape()
                .unwrap_or(&[])
                .iter()
                .cloned(),
        ),
        vec![
            (
                "properties",
                model_properties_data_schema().nullable().optional(),
            ),
            (
                "optionSpecs",
                model_option_specs_data_schema().nullable().optional(),
            ),
        ],
    ))
    .strict()
}

/// The input formats of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelInputFormatData {
    /// Text input.
    pub supports_text: bool,
    /// Image input.
    pub supports_image: bool,
    /// Video input.
    pub supports_video: bool,
    /// Audio input.
    pub supports_audio: bool,
    /// PDF input.
    pub supports_pdf: bool,
}

/// The output formats of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelOutputFormatData {
    /// Text output.
    pub supports_text: bool,
}

/// The complete properties of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelPropertiesData {
    /// Whether tool schemas must be MFJS.
    pub requires_mfjs_tool_schema: bool,
    /// The context window, in tokens.
    pub context_window: u64,
    /// The input formats.
    pub input_format: ModelInputFormatData,
    /// The output formats.
    pub output_format: ModelOutputFormatData,
    /// Whether the model calls tools.
    pub supports_tool_call: bool,
    /// Whether the model produces JSON-schema output.
    pub supports_json_schema_output: bool,
    /// Whether the model searches the web natively.
    pub supports_native_web_search: bool,
    /// Whether system messages may appear mid-conversation.
    pub supports_mid_conversation_system: bool,
}

/// A complete enum option spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnumOptionSpecData {
    /// The levels, weakest first.
    pub values: Vec<String>,
    /// The option map source.
    pub map: String,
}

/// A complete limit option spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitOptionSpecData {
    /// The largest value.
    pub max: u64,
    /// The option map source.
    pub map: String,
}

/// The complete option specs of a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelOptionSpecsData {
    /// The reasoning level.
    pub reasoning_level: EnumOptionSpecData,
    /// The output token limit.
    pub max_output_tokens: LimitOptionSpecData,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn first_issue_message(schema: &Schema, value: &Value) -> Option<String> {
        schema
            .safe_parse(value)
            .error
            .and_then(|error| error.issues.first().map(|issue| issue.message.clone()))
    }

    #[test]
    fn enum_option_specs_are_checked() {
        let schema = complete_enum_option_spec_data_schema();
        let valid = json!({"values": ["low", "high"], "map": "{\"effort\": reasoningLevel}"});
        let parsed = schema.parse(&valid).expect("accepted");
        let typed: EnumOptionSpecData = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.values, vec!["low".to_owned(), "high".to_owned()]);
        assert_eq!(
            first_issue_message(&schema, &json!({"values": [], "map": "{}"})).as_deref(),
            Some("reasoningLevel.values 不能为空")
        );
        assert_eq!(
            first_issue_message(&schema, &json!({"values": ["a", "a"], "map": "{}"})).as_deref(),
            Some("reasoningLevel.values 不能重复")
        );
        assert_eq!(
            first_issue_message(&schema, &json!({"values": [" "], "map": "{}"})).as_deref(),
            Some("reasoningLevel.values 必须是非空字符串")
        );
        assert!(
            !schema
                .safe_parse(&json!({"values": ["a"], "map": "1 +"}))
                .success
        );
    }

    #[test]
    fn sparse_schemas_accept_null_and_absent_fields() {
        let schema = model_config_data_schema();
        assert!(
            schema
                .safe_parse(
                    &json!({"enabled": null, "properties": {"contextWindow": 8192,
                "inputFormat": {"supportsImage": true}}, "optionSpecs": null})
                )
                .success
        );
        assert!(!schema.safe_parse(&json!({"unknown": 1})).success);
        let complete = json!({
            "requiresMfjsToolSchema": false, "contextWindow": 128000,
            "inputFormat": {"supportsText": true, "supportsImage": false, "supportsVideo": false,
                "supportsAudio": false, "supportsPdf": false},
            "outputFormat": {"supportsText": true},
            "supportsToolCall": true, "supportsJsonSchemaOutput": false,
            "supportsNativeWebSearch": false, "supportsMidConversationSystem": true
        });
        let parsed = complete_model_properties_data_schema()
            .parse(&complete)
            .expect("accepted");
        let typed: ModelPropertiesData = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(typed).expect("serializes"), complete);
    }
}
