//! Port of `apps/zcode-cli/packages/bootstrap/src/app/legacy-cli-personal-provider-config-importer.ts`
//! (224 lines): moves the explicit provider definitions of the old CLI user file
//! (`~/.polybius/cli/config.json`, keys `provider` and `model`) into the personal provider layer.
//!
//! Every value is pinned by `lanes/t4/model_side_probe.ts` (part I: 40 inputs and 6 files).
//!
//! Differences from the TypeScript:
//! - The importer returns the [`ProviderConfigLayerUpdate`]; it never writes. In the original the
//!   personal repository writes the result as `provider_config.json` once (the import runs only
//!   while that file does not exist). The screen of this port holds it in memory for the run
//!   (the coordinator's answer 4 of `lanes/t4/BRIEF-2.md`): `polybius::chat_config` calls
//!   [`read_legacy_cli_personal_provider_config`] and never stores its result.
//! - Thrown errors are [`LegacyCliImportError`]: `ZodError` (the schema's issues, zod's text),
//!   `UnsupportedLegacyCliProviderConfigError`, `SyntaxError` (node's `JSON.parse`
//!   wording, as `zc_adapters::config::file_config_adapter::js_json_parse` reproduces it), a read
//!   error other than a missing file (the Rust I/O text), and a provider configuration the
//!   classes refuse.
//! - `getDefaultConfigPath()` reads `os.homedir()`; here the home directory is a parameter.

use std::fmt;

use serde_json::{Map, Value};
use zc_adapters::config::file_config_adapter::js_json_parse;
use zc_adapters::config::get_default_config_path;
use zc_json::Maybe;
use zc_json::stringify::js_entries;
use zc_provider::config::model_config::{
    LimitOptionSpecConfigInput, ModelConfig, ModelConfigRules, ModelOptionSpecsConfig,
    ModelOptionSpecsConfigInput, ModelPropertiesConfig, ModelPropertiesConfigInput,
};
use zc_provider::config::provider_config::{
    ApiKeyAccessConfig, ApiKeyAccessConfigInput, ProviderAccessConfig, ProviderApiConfig,
    ProviderApiConfigInput, ProviderApiType, ProviderConfig, ProviderConfigInput,
    ProviderConfigMap, ProviderConfigRule, ProviderGroup,
};
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::ProviderConfigLayerUpdate;
use zc_schema::SchemaError;
use zc_shared::model_provider_types::BUILTIN_PROVIDER_TEMPLATE_IDS;
use zc_shared::model_selection::ModelSelection;

use super::legacy_cli_model_config::{js_trim, parse_legacy_cli_model_config};

/// The retired ZAPI provider: a main model on it is not imported as the default.
pub const RETIRED_ZAPI_PROVIDER_ID: &str = "builtin:zapi";

/// What the import throws in the TypeScript.
#[derive(Debug, Clone, PartialEq)]
pub enum LegacyCliImportError {
    /// `ZodError`: the legacy keys do not pass the schema.
    Schema(SchemaError),
    /// `UnsupportedLegacyCliProviderConfigError`: a provider declares `apiKeyRequired: false`,
    /// which the current configuration cannot express.
    Unsupported {
        /// The provider id (trimmed).
        provider_id: String,
    },
    /// `SyntaxError` of `JSON.parse`, with its message.
    Syntax(String),
    /// The file exists but could not be read.
    Io(String),
    /// A provider configuration class refused its input.
    Config(ProviderConfigError),
}

impl LegacyCliImportError {
    /// The JavaScript error name.
    pub fn name(&self) -> &'static str {
        match self {
            LegacyCliImportError::Schema(_) => "ZodError",
            LegacyCliImportError::Unsupported { .. } => "UnsupportedLegacyCliProviderConfigError",
            LegacyCliImportError::Syntax(_) => "SyntaxError",
            LegacyCliImportError::Io(_) | LegacyCliImportError::Config(_) => "Error",
        }
    }

    /// The JavaScript error message.
    pub fn message(&self) -> String {
        match self {
            LegacyCliImportError::Schema(error) => error.message(),
            LegacyCliImportError::Unsupported { provider_id } => {
                format!(
                    "\u{65e7} CLI Provider {provider_id} \u{542b}\u{6709}\u{6b63}\u{5f0f} Config \u{5c1a}\u{4e0d}\u{80fd}\u{8868}\u{8fbe}\u{7684}\u{6267}\u{884c}\u{5b57}\u{6bb5}"
                )
            }
            LegacyCliImportError::Syntax(message) | LegacyCliImportError::Io(message) => {
                message.clone()
            }
            LegacyCliImportError::Config(error) => error.to_string(),
        }
    }
}

impl fmt::Display for LegacyCliImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name(), self.message())
    }
}

impl std::error::Error for LegacyCliImportError {}

impl From<SchemaError> for LegacyCliImportError {
    fn from(error: SchemaError) -> Self {
        LegacyCliImportError::Schema(error)
    }
}

impl From<ProviderConfigError> for LegacyCliImportError {
    fn from(error: ProviderConfigError) -> Self {
        LegacyCliImportError::Config(error)
    }
}

/// `resolveLegacyProviderApiType(kind)`.
fn resolve_legacy_provider_api_type(kind: Option<&str>) -> ProviderApiType {
    match kind {
        Some("anthropic") => ProviderApiType::AnthropicMessages,
        Some("openai") => ProviderApiType::OpenaiResponses,
        _ => ProviderApiType::OpenaiChatCompletions,
    }
}

fn string_field<'a>(object: &'a Value, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn options_field<'a>(provider: &'a Value, key: &str) -> Option<&'a Value> {
    provider.get("options").and_then(|options| options.get(key))
}

fn api_key_access(api_key: Option<&str>) -> ProviderAccessConfig {
    ProviderAccessConfig::ApiKey(ApiKeyAccessConfig::new(ApiKeyAccessConfigInput {
        api_key: api_key.map_or(Maybe::Absent, |key| Maybe::Value(key.to_string())),
        ..ApiKeyAccessConfigInput::default()
    }))
}

/// `importLegacyCliPersonalProviderConfig({ input })`: the personal layer the old file declares.
pub fn import_legacy_cli_personal_provider_config(
    input: &Value,
) -> Result<ProviderConfigLayerUpdate, LegacyCliImportError> {
    let runtime_patch = parse_legacy_cli_model_config(input)?;
    let mut providers = ProviderConfigMap::empty();
    let mut models = ModelConfigRules::empty();

    for (raw_provider_id, provider) in runtime_patch.provider.unwrap_or_default() {
        let provider_id = js_trim(&raw_provider_id).to_string();
        if provider_id.is_empty() {
            continue;
        }
        // The standalone CLI also reads `builtin:*` / `source=custom` written by the old
        // desktop app. As the desktop import does: the old built-in static configuration and
        // account credentials are not moved; a pay-as-you-go API keeps only its key.
        let template_id = if provider_id == "builtin:bigmodel" {
            Some(BUILTIN_PROVIDER_TEMPLATE_IDS.bigmodel)
        } else if provider_id == "builtin:zai" {
            Some(BUILTIN_PROVIDER_TEMPLATE_IDS.zai)
        } else {
            None
        };
        if let Some(template_id) = template_id {
            let api_key = options_field(&provider, "apiKey")
                .and_then(Value::as_str)
                .map(js_trim)
                .filter(|key| !key.is_empty());
            if let Some(api_key) = api_key {
                let config = ProviderConfig::new(ProviderConfigInput {
                    group: Maybe::Value(ProviderGroup::StandardPersonal),
                    access: Maybe::Value(api_key_access(Some(api_key))),
                    ..ProviderConfigInput::default()
                })?;
                providers = providers.set_rule(ProviderConfigRule {
                    template_id: Maybe::Value(template_id.to_string()),
                    ..ProviderConfigRule::of(template_id, config)
                });
            }
            continue;
        }
        if provider_id.starts_with("builtin:") || provider_id.starts_with("account:") {
            continue;
        }
        match provider.get("source") {
            None => {}
            Some(Value::String(source)) if source == "custom" => {}
            Some(_) => continue,
        }
        if requires_unsupported_no_authentication(&provider) {
            return Err(LegacyCliImportError::Unsupported { provider_id });
        }
        let members = collect_legacy_cli_model_members(&provider);
        let model_ids: Vec<String> = members
            .iter()
            .map(|member| member.model_id.clone())
            .collect();
        let provider_name = string_field(&provider, "name").map(js_trim);
        let headers = merge_headers(&[
            provider.get("headers"),
            provider
                .get("options")
                .and_then(|options| options.get("headers")),
        ]);
        let config = ProviderConfig::new(ProviderConfigInput {
            group: Maybe::Value(ProviderGroup::StandardPersonal),
            access: Maybe::Value(api_key_access(
                options_field(&provider, "apiKey").and_then(Value::as_str),
            )),
            api: Maybe::Value(ProviderApiConfig::new(ProviderApiConfigInput {
                type_: Maybe::Value(resolve_legacy_provider_api_type(string_field(
                    &provider, "kind",
                ))),
                base_url: options_field(&provider, "baseURL")
                    .and_then(Value::as_str)
                    .map_or(Maybe::Absent, |url| Maybe::Value(url.to_string())),
                headers: headers.map_or(Maybe::Absent, Maybe::Value),
            })),
            personal_model_ids: if model_ids.is_empty() {
                Maybe::Absent
            } else {
                Maybe::Value(model_ids.clone())
            },
            model_order: if model_ids.is_empty() {
                Maybe::Absent
            } else {
                Maybe::Value(model_ids)
            },
            ..ProviderConfigInput::default()
        })?;
        providers = providers.set_rule(ProviderConfigRule {
            provider_name: match provider_name {
                Some(name) if !name.is_empty() && name != provider_id => {
                    Maybe::Value(name.to_string())
                }
                _ => Maybe::Absent,
            },
            ..ProviderConfigRule::of(provider_id.clone(), config)
        });
        for member in members {
            if member.context_window.is_none() && member.max_output_tokens.is_none() {
                continue;
            }
            let properties = member.context_window.map(|context_window| {
                ModelPropertiesConfig::new(ModelPropertiesConfigInput {
                    context_window: Maybe::Value(context_window),
                    ..ModelPropertiesConfigInput::default()
                })
            });
            let option_specs = member.max_output_tokens.map(|max| {
                ModelOptionSpecsConfig::new(ModelOptionSpecsConfigInput {
                    max_output_tokens: Maybe::Value(LimitOptionSpecConfigInput {
                        max: Maybe::Value(max),
                        ..LimitOptionSpecConfigInput::default()
                    }),
                    ..ModelOptionSpecsConfigInput::default()
                })
            });
            models = models.set_exact(
                &provider_id,
                &member.model_id,
                ModelConfig {
                    properties: properties.map_or(Maybe::Absent, Maybe::Value),
                    option_specs: option_specs.map_or(Maybe::Absent, Maybe::Value),
                    ..ModelConfig::empty()
                },
                None,
            )?;
        }
    }

    // The default selection and the providers come from the same read of the old file and are
    // imported only when the personal file is created for the first time. Clearing the default
    // later must not read the old main again.
    let default_model_selection = import_legacy_cli_configured_default(input)?;
    Ok(ProviderConfigLayerUpdate {
        providers,
        models,
        default_model_selection,
        ..ProviderConfigLayerUpdate::default()
    })
}

/// `readLegacyCliPersonalProviderConfig({ filePath })`: the import of the old user file
/// (`<home>/.polybius/cli/config.json` when no path is given). `None` when the file does not
/// exist or declares a provider the configuration cannot express yet (the migration is all or
/// nothing).
pub fn read_legacy_cli_personal_provider_config(
    file_path: Option<&str>,
    home: &str,
) -> Result<Option<ProviderConfigLayerUpdate>, LegacyCliImportError> {
    let file_path = file_path.map_or_else(|| get_default_config_path(home), str::to_string);
    let bytes = match std::fs::read(&file_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(LegacyCliImportError::Io(error.to_string())),
    };
    let raw =
        js_json_parse(&String::from_utf8_lossy(&bytes)).map_err(LegacyCliImportError::Syntax)?;
    match import_legacy_cli_personal_provider_config(&raw) {
        Ok(update) => Ok(Some(update)),
        Err(LegacyCliImportError::Unsupported { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// `importLegacyCliConfiguredDefault(input)`: the main model of the old file as the default
/// selection (none for the retired ZAPI provider).
pub fn import_legacy_cli_configured_default(
    input: &Value,
) -> Result<Option<ModelSelection>, SchemaError> {
    let main = parse_legacy_cli_model_config(input)?
        .model
        .and_then(|model| model.main);
    Ok(main
        .filter(|main| main.provider != RETIRED_ZAPI_PROVIDER_ID)
        .map(|main| ModelSelection {
            provider_id: main.provider,
            model_id: main.model,
            options: None,
        }))
}

struct LegacyCliModelMember {
    model_id: String,
    context_window: Option<i64>,
    max_output_tokens: Option<i64>,
}

fn collect_legacy_cli_model_members(provider: &Value) -> Vec<LegacyCliModelMember> {
    let mut seen: Vec<String> = Vec::new();
    let mut members = Vec::new();
    let Some(models) = provider.get("models").and_then(Value::as_object) else {
        return members;
    };
    for (model_key, model) in js_entries(models) {
        if model.get("deleted") == Some(&Value::Bool(true)) {
            continue;
        }
        let model_id = js_trim(string_field(model, "id").unwrap_or(model_key)).to_string();
        if model_id.is_empty() || seen.contains(&model_id) {
            continue;
        }
        seen.push(model_id.clone());
        let limit = model.get("limit");
        // `model.contextWindow ?? model.limit?.context`: a present window that is not a
        // positive integer does not fall back to `limit.context`.
        let context_window = model
            .get("contextWindow")
            .filter(|value| !value.is_null())
            .or_else(|| limit.and_then(|limit| limit.get("context")));
        // The evaluation still sets its budget in the old file; only the first import keeps
        // the numbers. Priority limit > options > top level; a missing context must not drop
        // an independent output limit.
        let max_output_tokens = [
            limit.and_then(|limit| limit.get("output")),
            model
                .get("options")
                .and_then(|options| options.get("max_tokens")),
            model.get("maxOutputTokens"),
        ]
        .into_iter()
        .find_map(positive_integer);
        members.push(LegacyCliModelMember {
            model_id,
            context_window: positive_integer(context_window),
            max_output_tokens,
        });
    }
    members
}

/// `mergeHeaders(...values)`: `Object.assign({}, ...values.filter(Boolean))`, absent when empty.
fn merge_headers(values: &[Option<&Value>]) -> Option<Map<String, Value>> {
    let mut result = Map::new();
    for value in values.iter().flatten() {
        if let Some(object) = value.as_object() {
            for (key, value) in js_entries(object) {
                result.insert(key.clone(), value.clone());
            }
        }
    }
    (!result.is_empty()).then_some(result)
}

/// `requiresUnsupportedNoAuthentication(provider)`.
fn requires_unsupported_no_authentication(provider: &Value) -> bool {
    options_field(provider, "apiKeyRequired") == Some(&Value::Bool(false))
}

/// `isPositiveInteger(value)`: a finite whole number above zero.
fn positive_integer(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number.fract() == 0.0 && number > 0.0).then_some(number as i64)
}

#[cfg(test)]
mod tests {
    //! The cases of `lanes/t4/model_side_probe.ts` part I, replayed: each input's personal layer
    //! as `encodeProviderConfigFile` prints it, its default selection, and the file reader.
    //! Expected lines: `lanes/t4/scratch/model-side-out/1796186031120.txt` (zod's pretty-printed
    //! issues compacted: every line break with the indentation after it is one space).
    use super::*;
    use serde_json::json;
    use zc_provider_node::provider_config_file_codec::encode_provider_config_file;

    const KEY: &str = "placeholder-not-a-key";

    fn llama() -> Value {
        json!({
            "provider": { "local": {
                "kind": "openai-compatible",
                "options": { "baseURL": "http://127.0.0.1:8080/v1", "apiKey": KEY },
                "models": { "m1": { "limit": { "context": 32768, "output": 4096 } } },
            } },
            "model": "local/m1",
        })
    }

    fn with_model(model: Value) -> Value {
        let mut value = llama();
        value["model"] = model;
        value
    }

    fn cases() -> Vec<(&'static str, Value)> {
        let mut small_model = llama();
        small_model["small_model"] = json!("local/m1");
        vec![
            ("llama", llama()),
            ("empty-object", json!({})),
            (
                "model-object-main-lite",
                with_model(json!({ "main": "local/m1", "lite": "local/m2" })),
            ),
            (
                "model-object-lite-only",
                with_model(json!({ "lite": "local/m2" })),
            ),
            ("model-object-empty", with_model(json!({}))),
            (
                "model-object-extra-key",
                with_model(json!({ "main": "local/m1", "other": "x/y" })),
            ),
            ("model-no-slash", with_model(json!("m1"))),
            ("model-leading-slash", with_model(json!("/m1"))),
            ("model-trailing-slash", with_model(json!("local/"))),
            ("model-trim", with_model(json!(" local / m1 "))),
            ("model-blank-provider", with_model(json!(" /m1"))),
            ("model-number", with_model(json!(5))),
            ("model-zapi", with_model(json!("builtin:zapi/glm-4.6"))),
            ("model-two-slashes", with_model(json!("local/org/m1"))),
            ("small-model", small_model),
            (
                "kind-anthropic-openai",
                json!({ "provider": {
                "a": { "kind": "anthropic", "name": "a", "options": { "apiKey": KEY, "baseURL": "http://127.0.0.1:1/x" } },
                "o": { "kind": "openai", "name": "Open", "options": { "apiKey": KEY } },
            } }),
            ),
            (
                "kind-missing",
                json!({ "provider": { "x": { "options": { "apiKey": KEY } } } }),
            ),
            (
                "kind-bad",
                json!({ "provider": { "x": { "kind": "gemini", "options": { "apiKey": KEY } } } }),
            ),
            (
                "npm-set",
                json!({ "provider": { "x": { "kind": "openai", "npm": "pkg" } } }),
            ),
            (
                "headers-merge",
                json!({ "provider": { "h": {
                "kind": "openai-compatible",
                "headers": { "A": "1", "B": "2" },
                "options": { "apiKey": KEY, "baseURL": "http://127.0.0.1:2/v1", "headers": { "B": "3", "C": "4" } },
            } } }),
            ),
            (
                "headers-empty",
                json!({ "provider": { "h": { "kind": "openai-compatible", "headers": {}, "options": { "headers": {} } } } }),
            ),
            (
                "builtin-templates",
                json!({ "provider": {
                "builtin:bigmodel": { "kind": "anthropic", "options": { "apiKey": format!(" {KEY} ") } },
                "builtin:zai": { "kind": "anthropic", "options": { "apiKey": "  " } },
                "builtin:other": { "kind": "anthropic", "options": { "apiKey": KEY } },
                "account:x": { "kind": "anthropic", "options": { "apiKey": KEY } },
                "desk": { "kind": "openai", "source": "desktop", "options": { "apiKey": KEY } },
                "cust": { "kind": "openai", "source": "custom", "options": { "apiKey": KEY } },
            } }),
            ),
            (
                "api-key-not-required",
                json!({ "provider": { "n": { "kind": "openai-compatible", "options": { "apiKeyRequired": false } } } }),
            ),
            (
                "api-key-required-true",
                json!({ "provider": { "n": { "kind": "openai-compatible", "options": { "apiKeyRequired": true } } } }),
            ),
            (
                "no-key",
                json!({ "provider": { "n": { "kind": "openai-compatible", "options": { "baseURL": "http://127.0.0.1:3/v1" } } } }),
            ),
            (
                "blank-key",
                json!({ "provider": { "n": { "kind": "openai-compatible", "options": { "apiKey": "" } } } }),
            ),
            (
                "no-options",
                json!({ "provider": { "n": { "kind": "openai-compatible" } } }),
            ),
            (
                "blank-baseurl",
                json!({ "provider": { "n": { "kind": "openai-compatible", "options": { "baseURL": "" } } } }),
            ),
            (
                "provider-id-trim",
                json!({ "provider": { " sp ": { "kind": "openai-compatible", "options": { "apiKey": KEY } }, "  ": { "kind": "openai" } } }),
            ),
            (
                "provider-name-same",
                json!({ "provider": { "p": { "kind": "openai", "name": " p " } } }),
            ),
            (
                "provider-name-blank",
                json!({ "provider": { "p": { "kind": "openai", "name": "" } } }),
            ),
            (
                "models-members",
                json!({ "provider": { "m": {
                "kind": "openai-compatible",
                "options": { "apiKey": KEY },
                "models": {
                    "a": { "contextWindow": 1000, "limit": { "context": 2000, "output": 300 }, "options": { "max_tokens": 200 }, "maxOutputTokens": 100 },
                    "b": { "id": " real-b ", "limit": { "context": 2000 }, "options": { "max_tokens": 200 }, "maxOutputTokens": 100 },
                    "c": { "options": { "max_tokens": 4096.5 }, "maxOutputTokens": 100 },
                    "d": { "id": "real-b", "maxOutputTokens": 7 },
                    "e": { "deleted": true, "maxOutputTokens": 7 },
                    "f": { "id": "  " },
                    "g": { "contextWindow": 1.5, "maxOutputTokens": 8 },
                    "h": {},
                    "i": { "options": { "max_tokens": -1 } },
                    "j": { "options": { "max_tokens": "100" } },
                },
            } } }),
            ),
            (
                "model-bad-context",
                json!({ "provider": { "m": { "kind": "openai", "models": { "a": { "contextWindow": -5 } } } } }),
            ),
            (
                "model-bad-modality",
                json!({ "provider": { "m": { "kind": "openai", "models": { "a": { "modalities": { "input": ["smell"] } } } } } }),
            ),
            (
                "model-reasoning-object",
                json!({ "provider": { "m": { "kind": "openai", "models": { "a": { "reasoning": { "enabled": true, "levels": ["low", "high"], "defaultLevel": "high" } } } } } }),
            ),
            ("array-input", json!([])),
            ("null-input", Value::Null),
            ("string-input", json!("local/m1")),
            ("provider-array", json!({ "provider": [] })),
            ("provider-not-object", json!({ "provider": { "x": 5 } })),
        ]
    }

    /// zod's pretty-printed issues on one line, as the expected lines hold them.
    fn compact(message: &str) -> String {
        message
            .lines()
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn print_error(error: &LegacyCliImportError) -> String {
        format!("THROWS {}: {}", error.name(), compact(&error.message()))
    }

    fn print_update(update: &ProviderConfigLayerUpdate) -> String {
        let encoded = encode_provider_config_file(update).expect("the layer encodes");
        zc_json::stringify::to_string(&encoded)
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let exe = std::env::current_exe().expect("test executable");
        let dir = exe
            .parent()
            .expect("deps directory")
            .join("zc-bootstrap-legacy-import-scratch")
            .join(name);
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    #[test]
    fn the_40_inputs_import_as_the_original_imported_them() {
        let mut lines = Vec::new();
        for (name, input) in cases() {
            let import = match import_legacy_cli_personal_provider_config(&input) {
                Ok(update) => print_update(&update),
                Err(error) => print_error(&error),
            };
            lines.push(format!("import\t{name}\t{import}"));
        }
        for (name, input) in cases() {
            if let Ok(selection) = import_legacy_cli_configured_default(&input) {
                let printed = match selection {
                    Some(selection) => zc_json::stringify::to_string(
                        &serde_json::to_value(&selection).expect("selection JSON"),
                    ),
                    None => "null".to_string(),
                };
                lines.push(format!("default\t{name}\t{printed}"));
            }
        }
        let expected: Vec<&str> = EXPECTED_IMPORT
            .lines()
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(lines.len(), expected.len(), "line count");
        for (actual, expected) in lines.iter().zip(expected) {
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn the_file_reader_answers_as_the_original_answered() {
        let dir = scratch("files");
        let files: [(&str, Option<String>); 6] = [
            ("missing", None),
            ("broken-json", Some("{\"provider\": ".to_string())),
            ("empty-text", Some(String::new())),
            (
                "refused-provider",
                Some(
                    json!({ "provider": { "n": { "kind": "openai-compatible", "options": { "apiKeyRequired": false } } }, "model": "n/m" })
                        .to_string(),
                ),
            ),
            ("invalid-model", Some(json!({ "model": "m1" }).to_string())),
            ("valid", Some(llama().to_string())),
        ];
        let mut lines = Vec::new();
        for (name, text) in files {
            let path = dir.join(format!("{name}.json"));
            // `missing.json` is never written by any test.
            if let Some(text) = text {
                std::fs::write(&path, text).expect("scratch file");
            }
            let printed = match read_legacy_cli_personal_provider_config(
                Some(&path.display().to_string()),
                "/nonexistent-home",
            ) {
                Ok(None) => "null".to_string(),
                Ok(Some(update)) => print_update(&update),
                Err(error) => print_error(&error),
            };
            lines.push(format!("read\t{name}\t{printed}"));
        }
        let expected: Vec<&str> = EXPECTED_READ
            .lines()
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(lines, expected);
    }

    #[test]
    fn without_a_path_the_reader_takes_the_user_file_of_the_home_directory() {
        let home = scratch("home");
        let config_dir = home.join(".polybius/cli");
        std::fs::create_dir_all(&config_dir).expect("config directory");
        std::fs::write(config_dir.join("config.json"), llama().to_string()).expect("user file");
        let update = read_legacy_cli_personal_provider_config(None, &home.display().to_string())
            .expect("readable")
            .expect("imported");
        assert_eq!(
            update.default_model_selection,
            Some(ModelSelection {
                provider_id: "local".to_string(),
                model_id: "m1".to_string(),
                options: None,
            })
        );
    }

    // The two messages of `JSON.parse` are node's: engine_errors_probe.out of lane t23, v26.15.0
    // (24.14.0, which the original's package names, is not measured).
    const EXPECTED_READ: &str = r##"
read	missing	null
read	broken-json	THROWS SyntaxError: Unexpected end of JSON input
read	empty-text	THROWS SyntaxError: Unexpected end of JSON input
read	refused-provider	null
read	invalid-model	THROWS ZodError: [ { "code": "custom", "path": [ "model" ], "message": "Model references must use provider/model format" } ]
read	valid	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]},"defaultModelSelection":{"providerId":"local","modelId":"m1"}}}
"##;

    // The one line with the original's Chinese text is the escaped piece of this `concat!`
    // (source files of this port are ASCII; a raw string cannot hold escapes).
    const EXPECTED_IMPORT: &str = concat!(
        r##"
import	llama	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]},"defaultModelSelection":{"providerId":"local","modelId":"m1"}}}
import	empty-object	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	model-object-main-lite	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]},"defaultModelSelection":{"providerId":"local","modelId":"m1"}}}
import	model-object-lite-only	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]}}}
import	model-object-empty	THROWS ZodError: [ { "code": "custom", "path": [ "model" ], "message": "Invalid input" } ]
import	model-object-extra-key	THROWS ZodError: [ { "code": "unrecognized_keys", "keys": [ "other" ], "path": [ "model" ], "message": "Unrecognized key: \"other\"" } ]
import	model-no-slash	THROWS ZodError: [ { "code": "custom", "path": [ "model" ], "message": "Model references must use provider/model format" } ]
import	model-leading-slash	THROWS ZodError: [ { "code": "custom", "path": [ "model" ], "message": "Model references must use provider/model format" } ]
import	model-trailing-slash	THROWS ZodError: [ { "code": "custom", "path": [ "model" ], "message": "Model references must use provider/model format" } ]
import	model-trim	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]},"defaultModelSelection":{"providerId":"local","modelId":"m1"}}}
import	model-blank-provider	THROWS ZodError: [ { "code": "custom", "path": [ "model" ], "message": "Model references must use provider/model format" } ]
import	model-number	THROWS ZodError: [ { "code": "invalid_union", "errors": [ [ { "expected": "string", "code": "invalid_type", "path": [], "message": "Invalid input: expected string, received number" } ], [ { "expected": "object", "code": "invalid_type", "path": [], "message": "Invalid input: expected object, received number" } ] ], "path": [ "model" ], "message": "Invalid input" } ]
import	model-zapi	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]}}}
import	model-two-slashes	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"local","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:8080/v1"},"personalModelIds":["m1"],"modelOrder":["m1"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"m1","config":{"properties":{"contextWindow":32768},"optionSpecs":{"maxOutputTokens":{"max":4096}}},"providerId":"local"}],"manualProviderModelRules":[]},"defaultModelSelection":{"providerId":"local","modelId":"org/m1"}}}
import	small-model	THROWS ZodError: [ { "expected": "never", "code": "invalid_type", "path": [ "small_model" ], "message": "Invalid input: expected never, received string" } ]
import	kind-anthropic-openai	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"a","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"anthropic-messages","baseUrl":"http://127.0.0.1:1/x"}}},{"providerId":"o","providerName":"Open","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-responses"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	kind-missing	THROWS ZodError: [ { "code": "invalid_value", "values": [ "anthropic", "openai", "openai-compatible" ], "path": [ "provider", "x", "kind" ], "message": "Invalid option: expected one of \"anthropic\"|\"openai\"|\"openai-compatible\"" } ]
import	kind-bad	THROWS ZodError: [ { "code": "invalid_value", "values": [ "anthropic", "openai", "openai-compatible" ], "path": [ "provider", "x", "kind" ], "message": "Invalid option: expected one of \"anthropic\"|\"openai\"|\"openai-compatible\"" } ]
import	npm-set	THROWS ZodError: [ { "expected": "never", "code": "invalid_type", "path": [ "provider", "x", "npm" ], "message": "Invalid input: expected never, received string" } ]
import	headers-merge	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"h","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:2/v1","headers":{"A":"1","B":"3","C":"4"}}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	headers-empty	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"h","config":{"group":"standard-personal","access":{"type":"api-key"},"api":{"type":"openai-chat-completions"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	builtin-templates	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"bigmodel-api","templateId":"bigmodel-api","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"}}},{"providerId":"cust","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-responses"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	api-key-not-required	THROWS UnsupportedLegacyCliProviderConfigError: "##,
        "\u{65e7} CLI Provider n \u{542b}\u{6709}\u{6b63}\u{5f0f} Config \u{5c1a}\u{4e0d}\u{80fd}\u{8868}\u{8fbe}\u{7684}\u{6267}\u{884c}\u{5b57}\u{6bb5}",
        r##"
import	api-key-required-true	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"n","config":{"group":"standard-personal","access":{"type":"api-key"},"api":{"type":"openai-chat-completions"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	no-key	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"n","config":{"group":"standard-personal","access":{"type":"api-key"},"api":{"type":"openai-chat-completions","baseUrl":"http://127.0.0.1:3/v1"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	blank-key	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"n","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":""},"api":{"type":"openai-chat-completions"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	no-options	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"n","config":{"group":"standard-personal","access":{"type":"api-key"},"api":{"type":"openai-chat-completions"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	blank-baseurl	THROWS ZodError: [ { "origin": "string", "code": "too_small", "minimum": 1, "inclusive": true, "path": [ "provider", "n", "options", "baseURL" ], "message": "Too small: expected string to have >=1 characters" } ]
import	provider-id-trim	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"sp","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	provider-name-same	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"p","config":{"group":"standard-personal","access":{"type":"api-key"},"api":{"type":"openai-responses"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	provider-name-blank	THROWS ZodError: [ { "origin": "string", "code": "too_small", "minimum": 1, "inclusive": true, "path": [ "provider", "p", "name" ], "message": "Too small: expected string to have >=1 characters" } ]
import	models-members	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"m","config":{"group":"standard-personal","access":{"type":"api-key","apiKey":"placeholder-not-a-key"},"api":{"type":"openai-chat-completions"},"personalModelIds":["a","real-b","c","g","h","i","j"],"modelOrder":["a","real-b","c","g","h","i","j"]}}]},"modelConfigRules":{"providerModelRules":[{"modelId":"a","config":{"properties":{"contextWindow":1000},"optionSpecs":{"maxOutputTokens":{"max":300}}},"providerId":"m"},{"modelId":"real-b","config":{"properties":{"contextWindow":2000},"optionSpecs":{"maxOutputTokens":{"max":200}}},"providerId":"m"},{"modelId":"c","config":{"optionSpecs":{"maxOutputTokens":{"max":100}}},"providerId":"m"},{"modelId":"g","config":{"optionSpecs":{"maxOutputTokens":{"max":8}}},"providerId":"m"}],"manualProviderModelRules":[]}}}
import	model-bad-context	THROWS ZodError: [ { "origin": "number", "code": "too_small", "minimum": 0, "inclusive": false, "path": [ "provider", "m", "models", "a", "contextWindow" ], "message": "Too small: expected number to be >0" } ]
import	model-bad-modality	THROWS ZodError: [ { "code": "invalid_value", "values": [ "text", "audio", "image", "video", "pdf" ], "path": [ "provider", "m", "models", "a", "modalities", "input", 0 ], "message": "Invalid option: expected one of \"text\"|\"audio\"|\"image\"|\"video\"|\"pdf\"" } ]
import	model-reasoning-object	{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"m","config":{"group":"standard-personal","access":{"type":"api-key"},"api":{"type":"openai-responses"},"personalModelIds":["a"],"modelOrder":["a"]}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}
import	array-input	THROWS ZodError: [ { "expected": "object", "code": "invalid_type", "path": [], "message": "Invalid input: expected object, received array" } ]
import	null-input	THROWS ZodError: [ { "expected": "object", "code": "invalid_type", "path": [], "message": "Invalid input: expected object, received null" } ]
import	string-input	THROWS ZodError: [ { "expected": "object", "code": "invalid_type", "path": [], "message": "Invalid input: expected object, received string" } ]
import	provider-array	THROWS ZodError: [ { "expected": "record", "code": "invalid_type", "path": [ "provider" ], "message": "Invalid input: expected record, received array" } ]
import	provider-not-object	THROWS ZodError: [ { "expected": "object", "code": "invalid_type", "path": [ "provider", "x" ], "message": "Invalid input: expected object, received number" } ]
default	llama	{"providerId":"local","modelId":"m1"}
default	empty-object	null
default	model-object-main-lite	{"providerId":"local","modelId":"m1"}
default	model-object-lite-only	null
default	model-trim	{"providerId":"local","modelId":"m1"}
default	model-zapi	null
default	model-two-slashes	{"providerId":"local","modelId":"org/m1"}
default	kind-anthropic-openai	null
default	headers-merge	null
default	headers-empty	null
default	builtin-templates	null
default	api-key-not-required	null
default	api-key-required-true	null
default	no-key	null
default	blank-key	null
default	no-options	null
default	provider-id-trim	null
default	provider-name-same	null
default	models-members	null
default	model-reasoning-object	null
"##
    );
}
