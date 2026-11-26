//! Port of `packages/provider-node/src/zcode-builtin-release.ts`: the release envelope of the
//! ZCode Built-in configuration (bundled file, active cache and remote download share it).
//!
//! Differences from the TypeScript: `Object.freeze` is ownership; `encode` returns a
//! `serde_json::Value` and fails like the TypeScript `toZCodeBuiltinJSON` (which throws on a
//! rule the schema refuses); thrown errors are [`ProviderNodeError`].

use serde_json::{Map, Value};
use zc_provider::config::model_config::ModelConfigRules;
use zc_provider::config::provider_config::{ProviderConfigMap, ProviderTemplateMap};
use zc_provider::config::schema::{
    parse_zcode_builtin_model_config_rules, parse_zcode_builtin_provider_config_rules,
};
use zc_schema::{Schema, literal, number, object, unknown};

use crate::provider_config_file_codec::ProviderNodeError;

/// The schema version of the release envelope.
pub const ZCODE_BUILTIN_RELEASE_SCHEMA_VERSION: i64 = 1;
const RETIRED_ZAPI_PROVIDER_ID: &str = "builtin:zapi";

/// The configuration a release carries.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeBuiltinConfigContent {
    /// The Built-in providers.
    pub providers: ProviderConfigMap,
    /// The Built-in templates.
    pub provider_templates: ProviderTemplateMap,
    /// The Built-in model rules.
    pub model_config_rules: ModelConfigRules,
}

/// One release of the Built-in configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeBuiltinRelease {
    /// Always [`ZCODE_BUILTIN_RELEASE_SCHEMA_VERSION`].
    pub schema_version: i64,
    /// The publication sequence number.
    pub revision: i64,
    /// The configuration.
    pub config: ZCodeBuiltinConfigContent,
}

fn release_schema() -> Schema {
    object([
        (
            "schemaVersion",
            literal(ZCODE_BUILTIN_RELEASE_SCHEMA_VERSION),
        ),
        (
            "revision",
            number().int().nonnegative().max(9_007_199_254_740_991_i64),
        ),
        (
            "config",
            object([
                ("providerConfigRules", unknown()),
                ("modelConfigRules", unknown()),
            ])
            .strict(),
        ),
    ])
    .strict()
}

/// Decodes and validates a release.
pub fn decode_zcode_builtin_release(
    input: &Value,
) -> Result<ZCodeBuiltinRelease, ProviderNodeError> {
    let parsed = release_schema().parse(input)?;
    let config = parsed.get("config").cloned().unwrap_or(Value::Null);
    let field = |key: &str| config.get(key).cloned().unwrap_or(Value::Null);
    let rules = parse_zcode_builtin_provider_config_rules(&field("providerConfigRules"))?;
    // ZAPI left the product: an old remote release or LKG must not publish it again through the
    // target host registry after the renderer's static entry was removed. The whole
    // incompatible release is refused, so the source falls back to a compatible candidate.
    if rules.providers.has(RETIRED_ZAPI_PROVIDER_ID) {
        return Err(ProviderNodeError::failed(format!(
            "ZCode Built-in Release 包含已退出的 Provider: {RETIRED_ZAPI_PROVIDER_ID}"
        )));
    }
    let revision = parsed
        .get("revision")
        .and_then(Value::as_f64)
        .map(|revision| revision as i64)
        .unwrap_or_default();
    Ok(ZCodeBuiltinRelease {
        schema_version: ZCODE_BUILTIN_RELEASE_SCHEMA_VERSION,
        revision,
        config: ZCodeBuiltinConfigContent {
            providers: rules.providers,
            provider_templates: rules.provider_templates,
            model_config_rules: parse_zcode_builtin_model_config_rules(&field("modelConfigRules"))?,
        },
    })
}

/// The JSON envelope of a release.
pub fn encode_zcode_builtin_release(
    release: &ZCodeBuiltinRelease,
) -> Result<Value, ProviderNodeError> {
    let json = |value: Result<Value, serde_json::Error>| {
        value.map_err(|error| ProviderNodeError::failed(error.to_string()))
    };
    let mut provider_config_rules = Map::new();
    provider_config_rules.insert(
        "templateRules".to_string(),
        json(serde_json::to_value(
            release.config.provider_templates.to_json(),
        ))?,
    );
    provider_config_rules.insert(
        "providerRules".to_string(),
        json(serde_json::to_value(release.config.providers.to_json()))?,
    );
    let mut config = Map::new();
    config.insert(
        "providerConfigRules".to_string(),
        Value::Object(provider_config_rules),
    );
    config.insert(
        "modelConfigRules".to_string(),
        json(serde_json::to_value(
            release.config.model_config_rules.to_zcode_builtin_json()?,
        ))?,
    );
    let mut envelope = Map::new();
    envelope.insert(
        "schemaVersion".to_string(),
        Value::from(ZCODE_BUILTIN_RELEASE_SCHEMA_VERSION),
    );
    envelope.insert("revision".to_string(), Value::from(release.revision));
    envelope.insert("config".to_string(), Value::Object(config));
    Ok(Value::Object(envelope))
}

/// `JSON.stringify(encodeZCodeBuiltinRelease(release))`.
pub fn serialize_zcode_builtin_release(
    release: &ZCodeBuiltinRelease,
) -> Result<String, ProviderNodeError> {
    Ok(zc_json::stringify::to_string(
        &encode_zcode_builtin_release(release)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(revision: i64, providers: Value) -> Value {
        json!({
            "schemaVersion": 1,
            "revision": revision,
            "config": {
                "providerConfigRules": {"templateRules": [], "providerRules": providers},
                "modelConfigRules": {
                    "modelRules": [], "modelApiRules": [], "providerSiteRules": [],
                    "templateModelRules": [], "builtinProviderModelRules": []
                }
            }
        })
    }

    #[test]
    fn a_release_round_trips() {
        let input = release(7, json!([]));
        let decoded = decode_zcode_builtin_release(&input).expect("the release decodes");
        assert_eq!(decoded.revision, 7);
        assert_eq!(
            serialize_zcode_builtin_release(&decoded).expect("the release encodes"),
            zc_json::stringify::to_string(&input)
        );
    }

    #[test]
    fn retired_providers_and_bad_envelopes_are_refused() {
        let retired = release(
            1,
            json!([{"providerId": "builtin:zapi", "config": {"group": "zai-family"}}]),
        );
        assert_eq!(
            decode_zcode_builtin_release(&retired)
                .expect_err("the retired provider is refused")
                .to_string(),
            "ZCode Built-in Release 包含已退出的 Provider: builtin:zapi"
        );
        assert!(decode_zcode_builtin_release(&release(-1, json!([]))).is_err());
        assert!(decode_zcode_builtin_release(&json!({"schemaVersion": 2})).is_err());
    }
}
