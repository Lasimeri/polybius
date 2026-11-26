//! Port of `packages/provider/src/config/manual-model-config.ts`: the leaves of a model
//! configuration that the personal "manual" mode owns.
//!
//! Differences from the TypeScript: `clearManualModelConfig` takes and returns the typed
//! [`ModelConfigObject`]; both functions return the `ZodError` of a failed parse as
//! [`ProviderConfigError::Schema`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_schema::{Kind, Schema};
use zc_shared::model_config::{
    EnumOptionSpecData, complete_model_config_data_schema, model_config_data_schema,
};

use super::model_config::ModelConfigObject;
use super::schema_validation::ProviderConfigError;

/// One field of an object schema (zod `.shape.name`); the names read here are fixed fields of
/// the shared model configuration schemas.
fn field_of(schema: &Schema, name: &str) -> Schema {
    schema
        .shape()
        .and_then(|shape| shape.iter().find(|(key, _)| key == name))
        .map(|(_, field)| field.clone())
        .expect("the model configuration schemas declare the field that is read from them")
}

/// The manual mode only freezes the leaves the product explicitly opens; a new system field
/// does not belong to the personal manual configuration by default.
pub fn manual_model_config_schema() -> Schema {
    let complete = complete_model_config_data_schema();
    let properties = field_of(&complete, "properties");
    let option_specs = field_of(&complete, "optionSpecs");
    complete.pick(&["enabled"]).extend([
        ("enabled", field_of(&model_config_data_schema(), "enabled")),
        (
            "properties",
            properties
                .pick(&[
                    "contextWindow",
                    "supportsJsonSchemaOutput",
                    "supportsNativeWebSearch",
                    "supportsMidConversationSystem",
                ])
                .extend([(
                    "inputFormat",
                    field_of(&properties, "inputFormat").pick(&[
                        "supportsImage",
                        "supportsVideo",
                        "supportsPdf",
                    ]),
                )]),
        ),
        (
            "optionSpecs",
            option_specs.pick(&["reasoningLevel"]).extend([(
                "maxOutputTokens",
                field_of(&option_specs, "maxOutputTokens").pick(&["max"]),
            )]),
        ),
    ])
}

/// The input formats the manual mode edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualModelInputFormat {
    /// Images are accepted.
    pub supports_image: bool,
    /// Videos are accepted.
    pub supports_video: bool,
    /// PDF documents are accepted.
    pub supports_pdf: bool,
}

/// The model properties the manual mode edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualModelProperties {
    /// The context window in tokens.
    pub context_window: i64,
    /// JSON Schema output is supported.
    pub supports_json_schema_output: bool,
    /// The provider's own web search is supported.
    pub supports_native_web_search: bool,
    /// System messages in the middle of a conversation are supported.
    pub supports_mid_conversation_system: bool,
    /// The input formats.
    pub input_format: ManualModelInputFormat,
}

/// The output token limit the manual mode edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualMaxOutputTokens {
    /// The largest number of output tokens.
    pub max: i64,
}

/// The option specs the manual mode edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualModelOptionSpecs {
    /// The reasoning levels and their option map.
    pub reasoning_level: EnumOptionSpecData,
    /// The output token limit.
    pub max_output_tokens: ManualMaxOutputTokens,
}

/// The type inferred from [`manual_model_config_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualModelConfig {
    /// The independent enabled switch (`undefined`, `null` or a boolean).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub enabled: Maybe<bool>,
    /// The edited properties.
    pub properties: ManualModelProperties,
    /// The edited option specs.
    pub option_specs: ManualModelOptionSpecs,
}

/// Extracting from a draft or an old complete rule reuses the schema structure, so no second
/// list of editable fields is kept.
pub fn extract_manual_model_config(
    input: &Value,
) -> Result<ManualModelConfig, ProviderConfigError> {
    let schema = manual_model_config_schema();
    let parsed = schema.parse(&pick_schema_fields(&schema, input))?;
    Ok(zc_schema::typed::from_value(parsed)?)
}

/// Keeps the independent `enabled` and the system leaves; restoring the smart configuration and
/// composing rules use the same field ownership.
pub fn clear_manual_model_config(
    input: &ModelConfigObject,
) -> Result<ModelConfigObject, ProviderConfigError> {
    let value = serde_json::to_value(input)
        .map_err(|error| ProviderConfigError::Failed(error.to_string()))?;
    let remaining = omit_schema_fields(&manual_model_config_schema().omit(&["enabled"]), &value);
    let parsed = model_config_data_schema().parse(&remaining)?;
    Ok(zc_schema::typed::from_value(parsed)?)
}

fn is_object_schema(schema: &Schema) -> bool {
    matches!(schema.kind(), Kind::Object(_))
}

fn omit_schema_fields(schema: &Schema, input: &Value) -> Value {
    let Value::Object(entries) = input else {
        return input.clone();
    };
    let shape = schema.shape().unwrap_or_default();
    let mut result = Map::new();
    for (key, value) in entries {
        let Some((_, child)) = shape.iter().find(|(name, _)| name == key) else {
            result.insert(key.clone(), value.clone());
            continue;
        };
        if !is_object_schema(child) || value.is_null() {
            continue;
        }
        if let Value::Object(remaining) = omit_schema_fields(child, value)
            && !remaining.is_empty()
        {
            result.insert(key.clone(), Value::Object(remaining));
        }
    }
    Value::Object(result)
}

fn pick_schema_fields(schema: &Schema, input: &Value) -> Value {
    let Value::Object(source) = input else {
        return input.clone();
    };
    let mut result = Map::new();
    for (key, child) in schema.shape().unwrap_or_default() {
        let Some(value) = source.get(key) else {
            continue;
        };
        let picked = if is_object_schema(child) {
            pick_schema_fields(child, value)
        } else {
            value.clone()
        };
        result.insert(key.clone(), picked);
    }
    Value::Object(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn full_config() -> Value {
        json!({
            "enabled": true,
            "properties": {
                "requiresMfjsToolSchema": false,
                "contextWindow": 200000,
                "inputFormat": {
                    "supportsText": true,
                    "supportsImage": true,
                    "supportsVideo": false,
                    "supportsAudio": false,
                    "supportsPdf": true
                },
                "outputFormat": {"supportsText": true},
                "supportsToolCall": true,
                "supportsJsonSchemaOutput": true,
                "supportsNativeWebSearch": false,
                "supportsMidConversationSystem": true
            },
            "optionSpecs": {
                "reasoningLevel": {"values": ["low", "high"], "map": "{'reasoning': {'effort': reasoningLevel}}"},
                "maxOutputTokens": {"max": 64000, "map": "{'max_tokens': maxOutputTokens}"}
            }
        })
    }

    #[test]
    fn extract_keeps_only_the_manual_leaves() {
        let manual = extract_manual_model_config(&full_config()).expect("a full config extracts");
        assert_eq!(
            serde_json::to_value(&manual).expect("manual config encodes"),
            json!({
                "enabled": true,
                "properties": {
                    "contextWindow": 200000,
                    "supportsJsonSchemaOutput": true,
                    "supportsNativeWebSearch": false,
                    "supportsMidConversationSystem": true,
                    "inputFormat": {"supportsImage": true, "supportsVideo": false, "supportsPdf": true}
                },
                "optionSpecs": {
                    "reasoningLevel": {"values": ["low", "high"], "map": "{'reasoning': {'effort': reasoningLevel}}"},
                    "maxOutputTokens": {"max": 64000}
                }
            })
        );
    }

    #[test]
    fn clear_keeps_enabled_and_system_leaves() {
        let input: ModelConfigObject =
            serde_json::from_value(full_config()).expect("a full config decodes");
        let cleared = clear_manual_model_config(&input).expect("a full config clears");
        assert_eq!(
            serde_json::to_value(&cleared).expect("cleared config encodes"),
            json!({
                "enabled": true,
                "properties": {
                    "requiresMfjsToolSchema": false,
                    "inputFormat": {"supportsText": true, "supportsAudio": false},
                    "outputFormat": {"supportsText": true},
                    "supportsToolCall": true
                },
                "optionSpecs": {"maxOutputTokens": {"map": "{'max_tokens': maxOutputTokens}"}}
            })
        );
    }

    #[test]
    fn extract_rejects_a_missing_manual_leaf() {
        let mut config = full_config();
        if let Some(properties) = config.get_mut("properties").and_then(Value::as_object_mut) {
            properties.remove("contextWindow");
        }
        assert!(extract_manual_model_config(&config).is_err());
    }
}
