//! Port of `packages/provider-node/src/provider-config-file-codec.ts`: the versioned codec of the
//! personal provider configuration file (`provider_config.json`).
//!
//! Differences from the TypeScript:
//! - The file is a `serde_json::Value` (JSON object key order preserved); `encode` returns one.
//! - The error class `UnsupportedProviderConfigVersionError` is a struct inside the crate error
//!   [`ProviderNodeError`], which also carries every error of `@zcode/provider`
//!   ([`ProviderConfigError`]); functions behind the `ProviderSource` traits of `zc-provider`
//!   convert it into a `ProviderConfigError` (`From`).
//! - The migration table is empty in the TypeScript as well; it stays a lookup that finds
//!   nothing, so a version below 1 reports the missing migrator.

use std::fmt;

use serde_json::{Map, Value};
use zc_libs::fsx::FsxError;
use zc_provider::config::manual_model_config::{
    extract_manual_model_config, manual_model_config_schema,
};
use zc_provider::config::schema::{
    parse_personal_model_config_rules, parse_personal_provider_config_map,
};
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::ProviderConfigLayerUpdate;
use zc_rt::{CancelReason, RtError};
use zc_schema::{Schema, SchemaError, array, literal, object, string, union, unknown};
use zc_shared::model_config::{complete_model_config_data_schema, model_config_data_schema};
use zc_shared::model_selection::{ModelSelection, model_selection_schema};

const CURRENT_SCHEMA_VERSION: i64 = 1;

/// A file format version this build cannot read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedProviderConfigVersionError {
    /// The message.
    pub message: String,
    /// The version found, `None` when there is none or it is not a non-negative integer.
    pub version: Option<i64>,
}

impl UnsupportedProviderConfigVersionError {
    /// The JS error name.
    pub const NAME: &'static str = "UnsupportedProviderConfigVersionError";

    fn new(message: impl Into<String>, version: Option<i64>) -> Self {
        UnsupportedProviderConfigVersionError {
            message: message.into(),
            version,
        }
    }
}

impl fmt::Display for UnsupportedProviderConfigVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UnsupportedProviderConfigVersionError {}

/// The error of the crate.
#[derive(Debug, Clone, PartialEq)]
pub enum ProviderNodeError {
    /// The file has a version this build cannot read.
    UnsupportedProviderConfigVersion(UnsupportedProviderConfigVersionError),
    /// Any error of `@zcode/provider`, a schema, an I/O step or a plain `Error`.
    Config(ProviderConfigError),
}

impl ProviderNodeError {
    /// A plain `Error` with `message`.
    pub fn failed(message: impl Into<String>) -> Self {
        ProviderNodeError::Config(ProviderConfigError::Failed(message.into()))
    }
}

impl fmt::Display for ProviderNodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProviderNodeError::UnsupportedProviderConfigVersion(error) => write!(f, "{error}"),
            ProviderNodeError::Config(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ProviderNodeError {}

impl From<ProviderConfigError> for ProviderNodeError {
    fn from(error: ProviderConfigError) -> Self {
        ProviderNodeError::Config(error)
    }
}

impl From<SchemaError> for ProviderNodeError {
    fn from(error: SchemaError) -> Self {
        ProviderNodeError::Config(ProviderConfigError::Schema(error))
    }
}

impl From<UnsupportedProviderConfigVersionError> for ProviderNodeError {
    fn from(error: UnsupportedProviderConfigVersionError) -> Self {
        ProviderNodeError::UnsupportedProviderConfigVersion(error)
    }
}

impl From<RtError> for ProviderNodeError {
    fn from(error: RtError) -> Self {
        ProviderNodeError::Config(error.into())
    }
}

impl From<CancelReason> for ProviderNodeError {
    fn from(reason: CancelReason) -> Self {
        ProviderNodeError::Config(ProviderConfigError::Cancelled(reason))
    }
}

impl From<FsxError> for ProviderNodeError {
    fn from(error: FsxError) -> Self {
        match error {
            FsxError::Cancelled(reason) => reason.into(),
            other => ProviderNodeError::failed(other.to_string()),
        }
    }
}

impl From<std::io::Error> for ProviderNodeError {
    fn from(error: std::io::Error) -> Self {
        ProviderNodeError::failed(error.to_string())
    }
}

impl From<serde_json::Error> for ProviderNodeError {
    /// A `JSON.parse` failure (`SyntaxError`).
    fn from(error: serde_json::Error) -> Self {
        ProviderNodeError::failed(error.to_string())
    }
}

impl From<ProviderNodeError> for ProviderConfigError {
    fn from(error: ProviderNodeError) -> Self {
        match error {
            ProviderNodeError::UnsupportedProviderConfigVersion(error) => {
                ProviderConfigError::Failed(error.message)
            }
            ProviderNodeError::Config(error) => error,
        }
    }
}

fn stored_provider_config_schema() -> Schema {
    object([
        ("schemaVersion", literal(CURRENT_SCHEMA_VERSION)),
        (
            "config",
            object([
                ("providerOrder", array(string().min(1)).optional()),
                ("providerConfigRules", unknown()),
                ("modelConfigRules", unknown()),
                ("defaultModelSelection", model_selection_schema().optional()),
            ])
            .strict(),
        ),
    ])
    .strict()
}

/// A migration from one version to the next (the table is empty).
type ProviderConfigFileMigration = fn(&Value) -> Value;

fn migration_for(_version: i64) -> Option<ProviderConfigFileMigration> {
    None
}

/// Decodes a personal configuration file into a layer update.
pub fn decode_provider_config_file(
    input: &Value,
) -> Result<ProviderConfigLayerUpdate, ProviderNodeError> {
    let mut candidate = input.clone();
    let Some(mut version) = read_schema_version(&candidate)? else {
        return Err(UnsupportedProviderConfigVersionError::new(
            "Provider Config 缺少 schemaVersion",
            None,
        )
        .into());
    };
    if version > CURRENT_SCHEMA_VERSION {
        return Err(UnsupportedProviderConfigVersionError::new(
            format!(
                "Provider Config schemaVersion {version} 高于当前支持的 {CURRENT_SCHEMA_VERSION}"
            ),
            Some(version),
        )
        .into());
    }
    while version < CURRENT_SCHEMA_VERSION {
        let Some(migration) = migration_for(version) else {
            return Err(UnsupportedProviderConfigVersionError::new(
                format!(
                    "缺少 Provider Config schemaVersion {version} 到 {} 的迁移器",
                    version + 1
                ),
                Some(version),
            )
            .into());
        };
        candidate = migration(&candidate);
        let next_version = require_schema_version(&candidate)?;
        if next_version != version + 1 {
            return Err(ProviderNodeError::failed(format!(
                "Provider Config 迁移器必须从 schemaVersion {version} 迁移到 {}",
                version + 1
            )));
        }
        version = next_version;
    }
    let parsed = stored_provider_config_schema().parse(&candidate)?;
    let config = parsed.get("config").cloned().unwrap_or(Value::Null);
    let field = |key: &str| config.get(key).cloned().unwrap_or(Value::Null);
    let provider_order: Option<Vec<String>> = match config.get("providerOrder") {
        Some(order) => Some(zc_schema::typed::from_value(order.clone())?),
        None => None,
    };
    let default_model_selection: Option<ModelSelection> = match config.get("defaultModelSelection")
    {
        Some(selection) => Some(zc_schema::typed::from_value(selection.clone())?),
        None => None,
    };
    Ok(ProviderConfigLayerUpdate {
        providers: parse_personal_provider_config_map(&field("providerConfigRules"))?,
        models: parse_personal_model_config_rules(&normalize_legacy_manual_rules(&field(
            "modelConfigRules",
        ))?)?,
        provider_order,
        default_model_selection,
        provider_templates: None,
    })
}

fn object_field(schema: &Schema, name: &str) -> Schema {
    schema
        .shape()
        .and_then(|shape| shape.iter().find(|(key, _)| key == name))
        .map(|(_, field)| field.clone())
        .expect("the model configuration schemas declare the field that is read from them")
}

fn legacy_complete_manual_schema() -> Schema {
    complete_model_config_data_schema().extend([(
        "enabled",
        object_field(&model_config_data_schema(), "enabled"),
    )])
}

// The old editor treated MFJS as a required manual leaf; now that it is hidden, only the old
// valid shape is recognized at the file boundary and the editable fields of today are
// extracted, so the whole personal configuration does not fail to load or keep freezing a
// system capability.
fn legacy_editable_manual_schema() -> Schema {
    let manual = manual_model_config_schema();
    let complete_properties = object_field(&complete_model_config_data_schema(), "properties");
    manual.extend([(
        "properties",
        object_field(&manual, "properties").extend([(
            "requiresMfjsToolSchema",
            object_field(&complete_properties, "requiresMfjsToolSchema"),
        )]),
    )])
}

fn normalize_legacy_manual_rules(input: &Value) -> Result<Value, ProviderNodeError> {
    let Some(record) = input.as_object() else {
        return Ok(input.clone());
    };
    let Some(Value::Array(rules)) = record.get("manualProviderModelRules") else {
        return Ok(input.clone());
    };
    let manual = manual_model_config_schema();
    let legacy = union(vec![
        legacy_complete_manual_schema(),
        legacy_editable_manual_schema(),
    ]);
    let mut normalized_rules = Vec::with_capacity(rules.len());
    for rule in rules {
        let Some(rule_record) = rule.as_object() else {
            normalized_rules.push(rule.clone());
            continue;
        };
        let config = rule_record.get("config").cloned().unwrap_or(Value::Null);
        if manual.safe_parse(&config).success {
            normalized_rules.push(rule.clone());
            continue;
        }
        // Only the old complete shape is recognized; unknown or broken configurations are not
        // passed off as success by dropping fields, and the public write entry still refuses
        // hidden leaves strictly.
        let parsed = legacy.safe_parse(&config);
        match (parsed.success, parsed.data) {
            (true, Some(data)) => {
                let extracted = extract_manual_model_config(&data)?;
                let mut next: Map<String, Value> = rule_record.clone();
                next.insert(
                    "config".to_string(),
                    serde_json::to_value(&extracted)
                        .map_err(|error| ProviderNodeError::failed(error.to_string()))?,
                );
                normalized_rules.push(Value::Object(next));
            }
            _ => normalized_rules.push(rule.clone()),
        }
    }
    let mut next = record.clone();
    next.insert(
        "manualProviderModelRules".to_string(),
        Value::Array(normalized_rules),
    );
    Ok(Value::Object(next))
}

/// Encodes a layer update as the personal configuration file.
pub fn encode_provider_config_file(
    update: &ProviderConfigLayerUpdate,
) -> Result<Value, ProviderNodeError> {
    let mut config = Map::new();
    if let Some(order) = &update.provider_order {
        config.insert(
            "providerOrder".to_string(),
            Value::Array(order.iter().cloned().map(Value::String).collect()),
        );
    }
    let mut provider_rules = Map::new();
    provider_rules.insert(
        "providerRules".to_string(),
        to_json_value(&update.providers.to_json())?,
    );
    config.insert(
        "providerConfigRules".to_string(),
        Value::Object(provider_rules),
    );
    config.insert(
        "modelConfigRules".to_string(),
        to_json_value(&update.models.to_personal_json()?)?,
    );
    if let Some(selection) = &update.default_model_selection {
        config.insert(
            "defaultModelSelection".to_string(),
            to_json_value(selection)?,
        );
    }
    let mut file = Map::new();
    file.insert(
        "schemaVersion".to_string(),
        Value::from(CURRENT_SCHEMA_VERSION),
    );
    file.insert("config".to_string(), Value::Object(config));
    Ok(Value::Object(file))
}

fn to_json_value<T: serde::Serialize>(value: &T) -> Result<Value, ProviderNodeError> {
    serde_json::to_value(value).map_err(|error| ProviderNodeError::failed(error.to_string()))
}

fn read_schema_version(input: &Value) -> Result<Option<i64>, ProviderNodeError> {
    let Some(version) = input
        .as_object()
        .and_then(|record| record.get("schemaVersion"))
    else {
        return Ok(None);
    };
    let integer = version
        .as_f64()
        .filter(|number| number.fract() == 0.0 && number.is_finite() && *number >= 0.0);
    match integer {
        Some(number) => Ok(Some(number as i64)),
        None => Err(UnsupportedProviderConfigVersionError::new(
            "Provider Config schemaVersion 必须是非负整数",
            None,
        )
        .into()),
    }
}

fn require_schema_version(input: &Value) -> Result<i64, ProviderNodeError> {
    read_schema_version(input)?.ok_or_else(|| {
        UnsupportedProviderConfigVersionError::new("Provider Config 迁移器必须产生版本化文件", None)
            .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(config: Value) -> Value {
        json!({"schemaVersion": 1, "config": config})
    }

    #[test]
    fn versions_are_checked_before_the_content() {
        let cases = [
            (
                json!({"config": {}}),
                "Provider Config 缺少 schemaVersion",
                None,
            ),
            (
                json!({"schemaVersion": 2}),
                "Provider Config schemaVersion 2 高于当前支持的 1",
                Some(2),
            ),
            (
                json!({"schemaVersion": -1}),
                "Provider Config schemaVersion 必须是非负整数",
                None,
            ),
            (
                json!({"schemaVersion": 1.5}),
                "Provider Config schemaVersion 必须是非负整数",
                None,
            ),
            (
                json!({"schemaVersion": 0}),
                "缺少 Provider Config schemaVersion 0 到 1 的迁移器",
                Some(0),
            ),
        ];
        for (input, message, version) in cases {
            match decode_provider_config_file(&input) {
                Err(ProviderNodeError::UnsupportedProviderConfigVersion(error)) => {
                    assert_eq!(error.message, message);
                    assert_eq!(error.version, version);
                }
                other => panic!("expected a version error for {input}, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_canonical_file_round_trips_byte_for_byte() {
        let input = file(json!({
            "providerOrder": ["new-provider"],
            "providerConfigRules": {"providerRules": [{
                "providerId": "new-provider",
                "providerName": "My Provider",
                "config": {
                    "group": "standard-personal",
                    "access": {"type": "api-key", "apiKey": "sk-test"},
                    "api": {"type": "openai-chat-completions", "baseUrl": "https://example.com/v1"},
                    "personalModelIds": ["m1"],
                    "modelOrder": ["m1"]
                }
            }]},
            "modelConfigRules": {
                "providerModelRules": [{"modelId": "m1", "config": {"enabled": true}, "providerId": "new-provider"}],
                "manualProviderModelRules": []
            },
            "defaultModelSelection": {"providerId": "new-provider", "modelId": "m1", "options": {"reasoningLevel": "high"}}
        }));
        let update = decode_provider_config_file(&input).expect("the file decodes");
        let encoded = encode_provider_config_file(&update).expect("the update encodes");
        assert_eq!(
            zc_json::stringify::to_string(&encoded),
            zc_json::stringify::to_string(&input)
        );
    }

    #[test]
    fn legacy_complete_manual_rules_are_reduced_to_the_manual_leaves() {
        let legacy_config = json!({
            "enabled": true,
            "properties": {
                "requiresMfjsToolSchema": false,
                "contextWindow": 1000,
                "inputFormat": {"supportsText": true, "supportsImage": false, "supportsVideo": false, "supportsAudio": false, "supportsPdf": false},
                "outputFormat": {"supportsText": true},
                "supportsToolCall": true,
                "supportsJsonSchemaOutput": false,
                "supportsNativeWebSearch": false,
                "supportsMidConversationSystem": true
            },
            "optionSpecs": {
                "reasoningLevel": {"values": ["high"], "map": "{'reasoning': {'effort': reasoningLevel}}"},
                "maxOutputTokens": {"max": 100, "map": "{'max_tokens': maxOutputTokens}"}
            }
        });
        let input = file(json!({
            "providerConfigRules": {"providerRules": [{"providerId": "p", "config": {"group": "standard-personal"}}]},
            "modelConfigRules": {
                "providerModelRules": [],
                "manualProviderModelRules": [{"modelId": "m", "config": legacy_config, "providerId": "p"}]
            }
        }));
        let update = decode_provider_config_file(&input).expect("the legacy file decodes");
        let encoded = encode_provider_config_file(&update).expect("the update encodes");
        assert_eq!(
            encoded["config"]["modelConfigRules"]["manualProviderModelRules"][0]["config"],
            json!({
                "enabled": true,
                "properties": {
                    "contextWindow": 1000,
                    "supportsJsonSchemaOutput": false,
                    "supportsNativeWebSearch": false,
                    "supportsMidConversationSystem": true,
                    "inputFormat": {"supportsImage": false, "supportsVideo": false, "supportsPdf": false}
                },
                "optionSpecs": {
                    "reasoningLevel": {"values": ["high"], "map": "{'reasoning': {'effort': reasoningLevel}}"},
                    "maxOutputTokens": {"max": 100}
                }
            })
        );
        assert!(encoded["config"].get("providerOrder").is_none());
    }
}
