//! Lane s04 harness: stand-in for the parts of `zc-shared` that lane s04 files import and whose
//! real files are still one-line stubs (lanes s06: `config_schema`, s09: `model_config`).
//! Compiled as the crate `zc_shared`; the real `model_selection.rs` and `errors.rs` are mounted.
//! Not part of the workspace. The stand-ins follow packages/shared/src/{config-schema,
//! model-config}.ts.
#![allow(dead_code)]

#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/errors.rs"]
pub mod errors;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/model_selection.rs"]
pub mod model_selection;

pub mod config_schema {
    use zc_schema::Schema;

    /// Every field keeps its schema and becomes nullable and optional.
    pub fn sparse_shape(shape: &[(String, Schema)]) -> Vec<(String, Schema)> {
        shape
            .iter()
            .map(|(key, schema)| (key.clone(), schema.nullable().optional()))
            .collect()
    }
}

pub mod model_config {
    use serde::{Deserialize, Serialize};
    use zc_option_map::compiler::compile_model_option_map;
    use zc_option_map::types::ModelOptionName;
    use zc_schema::{IssueSpec, Schema, array, boolean, number, object, string};

    use super::config_schema::sparse_shape;

    fn option_map_schema(variable_name: ModelOptionName) -> Schema {
        string().min(1).super_refine(move |value, context| {
            if let Some(source) = value.as_str() {
                if let Err(error) = compile_model_option_map(source, variable_name) {
                    context.add_issue(IssueSpec::custom(error.message));
                }
            }
        })
    }

    fn shape_of(schema: &Schema) -> &[(String, Schema)] {
        schema.shape().unwrap_or_default()
    }

    pub fn complete_enum_option_spec_data_schema() -> Schema {
        object([
            (
                "values",
                array(string().refine(
                    |value| value.as_str().is_some_and(|text| !text.trim().is_empty()),
                    "reasoningLevel.values 必须是非空字符串",
                ))
                .min(1)
                .with_message("reasoningLevel.values 不能为空")
                .refine(
                    |value| {
                        value.as_array().is_some_and(|items| {
                            let mut seen = std::collections::HashSet::new();
                            items.iter().all(|item| seen.insert(item.to_string()))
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

    pub fn complete_limit_option_spec_data_schema() -> Schema {
        object([
            ("max", number().int().positive()),
            ("map", option_map_schema(ModelOptionName::MaxOutputTokens)),
        ])
        .strict()
    }

    pub fn enum_option_spec_data_schema() -> Schema {
        let complete = complete_enum_option_spec_data_schema();
        object(sparse_shape(shape_of(&complete))).strict()
    }

    pub fn limit_option_spec_data_schema() -> Schema {
        let complete = complete_limit_option_spec_data_schema();
        object(sparse_shape(shape_of(&complete))).strict()
    }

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

    pub fn complete_model_output_format_data_schema() -> Schema {
        object([("supportsText", boolean())]).strict()
    }

    pub fn model_input_format_data_schema() -> Schema {
        let complete = complete_model_input_format_data_schema();
        object(sparse_shape(shape_of(&complete))).strict()
    }

    pub fn model_output_format_data_schema() -> Schema {
        let complete = complete_model_output_format_data_schema();
        object(sparse_shape(shape_of(&complete))).strict()
    }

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

    pub fn model_properties_data_schema() -> Schema {
        let complete = complete_model_properties_data_schema();
        object(sparse_shape(shape_of(&complete)).into_iter().chain([
            (
                "inputFormat".to_string(),
                model_input_format_data_schema().nullable().optional(),
            ),
            (
                "outputFormat".to_string(),
                model_output_format_data_schema().nullable().optional(),
            ),
        ]))
        .strict()
    }

    pub fn complete_model_option_specs_data_schema() -> Schema {
        object([
            ("reasoningLevel", complete_enum_option_spec_data_schema()),
            ("maxOutputTokens", complete_limit_option_spec_data_schema()),
        ])
        .strict()
    }

    pub fn model_option_specs_data_schema() -> Schema {
        let complete = complete_model_option_specs_data_schema();
        object(sparse_shape(shape_of(&complete)).into_iter().chain([
            (
                "reasoningLevel".to_string(),
                enum_option_spec_data_schema().nullable().optional(),
            ),
            (
                "maxOutputTokens".to_string(),
                limit_option_spec_data_schema().nullable().optional(),
            ),
        ]))
        .strict()
    }

    pub fn complete_model_config_data_schema() -> Schema {
        object([
            ("enabled", boolean()),
            ("properties", complete_model_properties_data_schema()),
            ("optionSpecs", complete_model_option_specs_data_schema()),
        ])
        .strict()
    }

    pub fn model_config_data_schema() -> Schema {
        let complete = complete_model_config_data_schema();
        object(sparse_shape(shape_of(&complete)).into_iter().chain([
            (
                "properties".to_string(),
                model_properties_data_schema().nullable().optional(),
            ),
            (
                "optionSpecs".to_string(),
                model_option_specs_data_schema().nullable().optional(),
            ),
        ]))
        .strict()
    }

    /// `z.infer<typeof completeEnumOptionSpecDataSchema>`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct EnumOptionSpecData {
        pub values: Vec<String>,
        pub map: String,
    }

    /// `z.infer<typeof completeLimitOptionSpecDataSchema>`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LimitOptionSpecData {
        pub max: i64,
        pub map: String,
    }
}
