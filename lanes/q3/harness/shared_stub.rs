//! Lane q3 harness: a stand-in crate `zc_shared` for type-checking zc-provider and
//! zc-provider-node while the real zc-shared does not compile (lanes q1/q2 mid-work).
//! The finished files `errors.rs`, `model_selection.rs` and `config_schema.rs` are mounted; the
//! modules below are written after packages/shared/src/{model-config,account-provider-state}.ts
//! with the names q3 predicts (lanes/q3/STATUS.md). Not part of the workspace.
#![allow(dead_code)]

pub mod errors {
    #[derive(Debug, Clone, PartialEq)]
    pub struct SharedError(pub String);

    impl SharedError {
        pub fn message(text: impl Into<String>) -> SharedError {
            SharedError(text.into())
        }
    }

    impl From<zc_schema::SchemaError> for SharedError {
        fn from(error: zc_schema::SchemaError) -> SharedError {
            SharedError(error.to_string())
        }
    }
}
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/model_selection.rs"]
pub mod model_selection;
#[path = "/path/to/polybius-dev/Rust-Port/crates/zc-shared/src/config_schema.rs"]
pub mod config_schema;

pub mod official_platform_policy {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum OfficialServiceKey {
        Marketplace,
        ClientConfig,
    }

    pub fn is_official_service_enabled(_key: OfficialServiceKey) -> bool {
        false
    }
}

pub mod model_provider_types {
    pub fn is_builtin_model_provider_id(id: &str) -> bool {
        id.starts_with("account:")
    }

    pub fn is_start_plan_model_provider_id(id: &str) -> bool {
        id.ends_with("-start-plan")
    }
}

pub mod off_peak_types {
    pub struct OffPeakProviderIds {
        pub zai: &'static str,
        pub bigmodel: &'static str,
    }

    pub const OFF_PEAK_PROVIDER_IDS: OffPeakProviderIds = OffPeakProviderIds {
        zai: "account:zai-offpeak-idle-plan",
        bigmodel: "account:bigmodel-offpeak-idle-plan",
    };
}

pub mod account_provider_state {
    use serde::{Deserialize, Serialize};
    use zc_schema::{Schema, enum_};

    pub fn account_provider_unavailable_reason_schema() -> Schema {
        enum_(&["not-authenticated", "not-connected", "credential-failed", "not-entitled"])
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum AccountProviderUnavailableReason {
        NotAuthenticated,
        NotConnected,
        CredentialFailed,
        NotEntitled,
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
            if let Some(source) = value.as_str()
                && let Err(error) = compile_model_option_map(source, variable_name)
            {
                context.add_issue(IssueSpec::custom(error.message));
            }
        })
    }

    fn shape_of(schema: &Schema) -> Vec<(String, Schema)> {
        schema.shape().unwrap_or_default().to_vec()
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
        object(sparse_shape(shape_of(&complete_enum_option_spec_data_schema()))).strict()
    }

    pub fn limit_option_spec_data_schema() -> Schema {
        object(sparse_shape(shape_of(&complete_limit_option_spec_data_schema()))).strict()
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
        object(sparse_shape(shape_of(&complete_model_input_format_data_schema()))).strict()
    }

    pub fn model_output_format_data_schema() -> Schema {
        object(sparse_shape(shape_of(&complete_model_output_format_data_schema()))).strict()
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
        let mut shape = sparse_shape(shape_of(&complete_model_properties_data_schema()));
        shape.push(("inputFormat".to_string(), model_input_format_data_schema().nullable().optional()));
        shape.push(("outputFormat".to_string(), model_output_format_data_schema().nullable().optional()));
        object(shape).strict()
    }

    pub fn complete_model_option_specs_data_schema() -> Schema {
        object([
            ("reasoningLevel", complete_enum_option_spec_data_schema()),
            ("maxOutputTokens", complete_limit_option_spec_data_schema()),
        ])
        .strict()
    }

    pub fn model_option_specs_data_schema() -> Schema {
        let mut shape = sparse_shape(shape_of(&complete_model_option_specs_data_schema()));
        shape.push(("reasoningLevel".to_string(), enum_option_spec_data_schema().nullable().optional()));
        shape.push(("maxOutputTokens".to_string(), limit_option_spec_data_schema().nullable().optional()));
        object(shape).strict()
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
        let mut shape = sparse_shape(shape_of(&complete_model_config_data_schema()));
        shape.push(("properties".to_string(), model_properties_data_schema().nullable().optional()));
        shape.push(("optionSpecs".to_string(), model_option_specs_data_schema().nullable().optional()));
        object(shape).strict()
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ModelInputFormatData {
        pub supports_text: bool,
        pub supports_image: bool,
        pub supports_video: bool,
        pub supports_audio: bool,
        pub supports_pdf: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ModelOutputFormatData {
        pub supports_text: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ModelPropertiesData {
        pub requires_mfjs_tool_schema: bool,
        pub context_window: i64,
        pub input_format: ModelInputFormatData,
        pub output_format: ModelOutputFormatData,
        pub supports_tool_call: bool,
        pub supports_json_schema_output: bool,
        pub supports_native_web_search: bool,
        pub supports_mid_conversation_system: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct EnumOptionSpecData {
        pub values: Vec<String>,
        pub map: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LimitOptionSpecData {
        pub max: i64,
        pub map: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ModelOptionSpecsData {
        pub reasoning_level: EnumOptionSpecData,
        pub max_output_tokens: LimitOptionSpecData,
    }
}
