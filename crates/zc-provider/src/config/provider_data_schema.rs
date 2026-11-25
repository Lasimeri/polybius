//! Port of `packages/provider/src/config/provider-data-schema.ts`: the schemas of the provider
//! configuration data (access, API, logo, template, the complete forms that execution needs and
//! the sparse forms that overlays use).
//!
//! The TypeScript infers the data types from these schemas; the Rust structs live in
//! `provider_config.rs` (`ProviderConfigObject`, `ApiKeyAccessConfigObject`, ...).

use serde_json::json;
use zc_json::number::is_js_whitespace;
use zc_schema::{
    RefineParams, Schema, array, boolean, discriminated_union, enum_, literal, object, record,
    string,
};
use zc_shared::config_schema::sparse_shape;

/// The fields of an object schema (zod `.shape`). Every schema passed here is an object by
/// construction.
fn shape_of(schema: &Schema) -> &[(String, Schema)] {
    schema.shape().unwrap_or_default()
}

/// One field of an object schema (zod `.shape.name`). The name is one of the fixed fields of
/// the schemas of this file.
fn field_of(schema: &Schema, name: &str) -> Schema {
    shape_of(schema)
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, field)| field.clone())
        .expect("the schemas of this file declare the field that is read from them")
}

/// `ProviderApiType`: the wire protocol of a provider.
pub fn provider_api_type_data_schema() -> Schema {
    enum_(&[
        "anthropic-messages",
        "openai-chat-completions",
        "openai-responses",
    ])
}

/// `ProviderGroup`.
pub fn provider_group_data_schema() -> Schema {
    enum_(&["standard-personal", "zai-family", "bigmodel-family"])
}

/// `ZhipuAccountMode`.
pub fn zhipu_account_mode_data_schema() -> Schema {
    enum_(&[
        "start-plan",
        "individual-coding-plan",
        "team-coding-plan",
        "off-peak",
        // Access class of the high-speed card; the same values as
        // `zcodeProviderAccountAccessSchema.mode`, a change needs both places.
        "highspeed",
    ])
}

/// `ProviderVisibility`.
pub fn provider_visibility_data_schema() -> Schema {
    enum_(&["visible", "hidden"])
}

/// `ProviderLogoRef`.
pub fn provider_logo_data_schema() -> Schema {
    object([
        ("type", literal("builtin")),
        ("key", string().min(1)),
    ])
    .strict()
}

fn non_blank_required_string() -> Schema {
    string().refine(
        |value| {
            value
                .as_str()
                .is_some_and(|text| !text.trim_matches(is_js_whitespace).is_empty())
        },
        RefineParams::new()
            .message("必填配置不能为空")
            .params(json!({ "configIssueCode": "required-field-missing" })),
    )
}

/// The sparse API key access (`api-key` and `zhipu-coding-plan-api-key`).
pub fn api_key_access_data_schema() -> Schema {
    object([
        ("type", enum_(&["api-key", "zhipu-coding-plan-api-key"])),
        ("apiKey", string().nullable().optional()),
        ("apiKeyManagementUrl", string().url().nullable().optional()),
    ])
    .strict()
}

/// The complete API key access: `apiKey` must be present and not blank.
pub fn complete_api_key_access_data_schema() -> Schema {
    api_key_access_data_schema().extend([("apiKey", non_blank_required_string())])
}

/// The complete account access.
pub fn complete_zhipu_account_access_data_schema() -> Schema {
    object([
        ("type", literal("zhipu-account")),
        ("accountType", enum_(&["zai", "bigmodel"])),
        ("mode", zhipu_account_mode_data_schema()),
        ("entitled", boolean()),
    ])
    .strict()
}

/// The sparse account access: every field but `type` may be absent or `null`.
pub fn zhipu_account_access_data_schema() -> Schema {
    let complete = complete_zhipu_account_access_data_schema();
    object(sparse_shape(shape_of(&complete).to_vec()).into_iter().chain([(
        "type".to_string(),
        field_of(&complete, "type"),
    )]))
    .strict()
}

/// The sparse access of a provider (by `type`).
pub fn provider_access_data_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            api_key_access_data_schema(),
            zhipu_account_access_data_schema(),
        ],
    )
}

/// The complete access of a provider (by `type`).
pub fn complete_provider_access_data_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            complete_api_key_access_data_schema(),
            complete_zhipu_account_access_data_schema(),
        ],
    )
}

/// The complete API of a provider: protocol, a valid base URL and the optional headers.
pub fn complete_provider_api_data_schema() -> Schema {
    object([
        ("type", provider_api_type_data_schema()),
        (
            "baseUrl",
            non_blank_required_string().pipe(string().url()),
        ),
        (
            "headers",
            record(string(), string()).readonly().nullable().optional(),
        ),
    ])
    .strict()
}

/// The sparse API of a provider.
pub fn provider_api_data_schema() -> Schema {
    let complete = complete_provider_api_data_schema();
    object(sparse_shape(shape_of(&complete).to_vec()).into_iter().chain([(
        "baseUrl".to_string(),
        string().url().nullable().optional(),
    )]))
    .strict()
}

/// The personal API: it may hold an endpoint that is still being edited. The complete schema
/// still rejects it and the rejection only affects the admission of that provider.
pub fn personal_provider_api_data_schema() -> Schema {
    provider_api_data_schema().extend([("baseUrl", string().nullable().optional())])
}

fn model_ids_data_schema() -> Schema {
    array(string().min(1)).readonly().nullable().optional()
}

/// The sparse provider configuration.
pub fn provider_config_data_schema() -> Schema {
    object([
        ("group", provider_group_data_schema().nullable().optional()),
        ("logo", provider_logo_data_schema().nullable().optional()),
        (
            "access",
            provider_access_data_schema().nullable().optional(),
        ),
        ("api", provider_api_data_schema().nullable().optional()),
        ("builtinModelIds", model_ids_data_schema()),
        ("personalModelIds", model_ids_data_schema()),
        ("modelOrder", model_ids_data_schema()),
        (
            "visibility",
            provider_visibility_data_schema().nullable().optional(),
        ),
    ])
    .strict()
}

/// The complete provider configuration: group, access and API are required.
pub fn complete_provider_config_data_schema() -> Schema {
    provider_config_data_schema().extend([
        ("group", provider_group_data_schema()),
        ("access", complete_provider_access_data_schema()),
        ("api", complete_provider_api_data_schema()),
    ])
}

/// The localized names of a provider template.
pub fn provider_template_name_map_data_schema() -> Schema {
    object([
        ("zh-CN", string().min(1).optional()),
        ("en-US", string().min(1).optional()),
        ("fa-IR", string().min(1).optional()),
    ])
    .strict()
}

/// A provider template: identity, names and the provider configuration it stands for.
pub fn provider_template_data_schema() -> Schema {
    object([
        ("templateId", string().min(1)),
        (
            "templateNameMap",
            provider_template_name_map_data_schema(),
        ),
        ("config", provider_config_data_schema()),
    ])
    .strict()
}
