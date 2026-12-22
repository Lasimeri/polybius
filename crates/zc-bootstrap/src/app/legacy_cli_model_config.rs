//! Port of `apps/zcode-cli/packages/bootstrap/src/app/legacy-cli-model-config.ts` (124 lines):
//! the smallest private parsing boundary of the published old CLI JSON (`provider`, `model`,
//! `small_model` of `~/.polybius/cli/config.json`); its result may only be imported into the
//! current configuration at once (`legacy_cli_personal_provider_config_importer`).
//!
//! Differences from the TypeScript:
//! - The zod 4 schema is a `zc_schema` tree with the same shape; a refused input returns the
//!   [`SchemaError`] whose `message()` is zod's (pinned by `lanes/t4/model_side_probe.ts`).
//! - The providers of the projection are the parsed JSON objects (the schema keeps every unknown
//!   key, `.passthrough()`), in JavaScript key order (`Object.entries`), not typed records: the
//!   importer reads the few fields it needs from them by name, as the TypeScript does.

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_json::stringify::js_entries;
use zc_schema::{
    Schema, SchemaError, array, boolean, enum_, never, number, object, record, string, union,
    unknown,
};

/// `provider/model` of a legacy model reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyModelTarget {
    /// The provider id (trimmed).
    pub provider: String,
    /// The model id (trimmed; may itself contain `/`).
    pub model: String,
}

/// The `model` key: a reference, or `{ main?, lite? }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyCliModelTargets {
    /// The main model.
    pub main: Option<LegacyModelTarget>,
    /// The lite model.
    pub lite: Option<LegacyModelTarget>,
}

/// `LegacyCliModelConfigProjection`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LegacyCliModelConfigProjection {
    /// The model references, absent when neither main nor lite parsed.
    pub model: Option<LegacyCliModelTargets>,
    /// The parsed providers (`LegacyCliProvider` objects) in JavaScript key order.
    pub provider: Option<Vec<(String, Value)>>,
}

fn string_record_schema() -> Schema {
    record(string(), string())
}

fn unknown_record_schema() -> Schema {
    record(string(), unknown())
}

fn positive_number_schema() -> Schema {
    number().finite().positive()
}

fn reasoning_capability_schema() -> Schema {
    object([
        ("enabled", boolean().optional()),
        ("levels", array(string().min(1)).optional()),
        ("defaultLevel", string().min(1).optional()),
        (
            "providerOptionsByLevel",
            record(string(), unknown_record_schema()).optional(),
        ),
    ])
}

fn modality_list_schema() -> Schema {
    array(enum_(&["text", "audio", "image", "video", "pdf"])).optional()
}

fn provider_model_schema() -> Schema {
    object([
        ("id", string().min(1).optional()),
        ("name", string().min(1).optional()),
        ("attachment", boolean().optional()),
        (
            "reasoning",
            union(vec![boolean(), reasoning_capability_schema()]).optional(),
        ),
        ("tool_call", boolean().optional()),
        ("structured_output", boolean().optional()),
        ("supportsImages", boolean().optional()),
        ("supportsPdf", boolean().optional()),
        ("supportsVideo", boolean().optional()),
        ("supportsToolCall", boolean().optional()),
        ("supportsJsonSchemaOutput", boolean().optional()),
        ("contextWindow", positive_number_schema().optional()),
        ("maxOutputTokens", positive_number_schema().optional()),
        (
            "limit",
            object([
                ("context", positive_number_schema().optional()),
                ("output", positive_number_schema().optional()),
            ])
            .optional(),
        ),
        (
            "modalities",
            object([
                ("input", modality_list_schema()),
                ("output", modality_list_schema()),
            ])
            .optional(),
        ),
        ("options", unknown_record_schema().optional()),
        ("headers", string_record_schema().optional()),
    ])
    .passthrough()
}

fn provider_schema() -> Schema {
    object([
        ("kind", enum_(&["anthropic", "openai", "openai-compatible"])),
        ("name", string().min(1).optional()),
        ("npm", never().optional()),
        (
            "options",
            object([
                // A published configuration writes an empty string for a key not filled in yet;
                // that must not refuse the whole upgrade input.
                ("apiKey", string().optional()),
                ("baseURL", string().min(1).optional()),
                ("apiKeyRequired", boolean().optional()),
                ("headers", string_record_schema().optional()),
            ])
            .passthrough()
            .optional(),
        ),
        ("headers", string_record_schema().optional()),
        (
            "models",
            record(string(), provider_model_schema()).optional(),
        ),
    ])
    .passthrough()
}

fn model_selection_schema() -> Schema {
    string().refine(
        |value| parse_model_target(value.as_str()).is_some(),
        "Model references must use provider/model format",
    )
}

fn legacy_root_schema() -> Schema {
    object([
        ("provider", record(string(), provider_schema()).optional()),
        (
            "model",
            union(vec![
                model_selection_schema(),
                object([
                    ("main", model_selection_schema().optional()),
                    ("lite", model_selection_schema().optional()),
                ])
                .strict()
                .refine(
                    |value| value.get("main").is_some() || value.get("lite").is_some(),
                    None,
                ),
            ])
            .optional(),
        ),
        ("small_model", never().optional()),
    ])
    .passthrough()
}

/// `parseLegacyCliModelConfig(value)`: validates the old keys and projects them.
pub fn parse_legacy_cli_model_config(
    value: &Value,
) -> Result<LegacyCliModelConfigProjection, SchemaError> {
    let parsed = legacy_root_schema().parse(value)?;
    let raw_model = parsed.get("model");
    let main = match raw_model {
        Some(Value::String(reference)) => parse_model_target(Some(reference)),
        Some(other) => parse_model_target(other.get("main").and_then(Value::as_str)),
        None => None,
    };
    let lite = match raw_model {
        Some(Value::Object(object)) => {
            parse_model_target(object.get("lite").and_then(Value::as_str))
        }
        _ => None,
    };
    let model = (main.is_some() || lite.is_some()).then_some(LegacyCliModelTargets { main, lite });
    let provider = parsed
        .get("provider")
        .and_then(Value::as_object)
        .map(|map| {
            js_entries(map)
                .into_iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        });
    Ok(LegacyCliModelConfigProjection { model, provider })
}

/// JavaScript `String.prototype.trim`.
pub(crate) fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

/// `parseModelTarget(value)`: `provider/model` split at the first `/`, both sides trimmed and
/// non-empty.
pub fn parse_model_target(value: Option<&str>) -> Option<LegacyModelTarget> {
    let value = value.filter(|value| !value.is_empty())?;
    // `/` is one byte and one UTF-16 unit, so its byte index answers `indexOf` and the
    // `separator === value.length - 1` test alike.
    let separator = value.find('/')?;
    if separator == 0 || separator == value.len() - 1 {
        return None;
    }
    let provider = js_trim(&value[..separator]);
    let model = js_trim(&value[separator + 1..]);
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    Some(LegacyModelTarget {
        provider: provider.to_string(),
        model: model.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn target(provider: &str, model: &str) -> Option<LegacyModelTarget> {
        Some(LegacyModelTarget {
            provider: provider.to_string(),
            model: model.to_string(),
        })
    }

    #[test]
    fn model_targets_split_at_the_first_slash_and_trim_both_sides() {
        assert_eq!(parse_model_target(Some("local/m1")), target("local", "m1"));
        assert_eq!(
            parse_model_target(Some(" local / m1 ")),
            target("local", "m1")
        );
        assert_eq!(
            parse_model_target(Some("local/org/m1")),
            target("local", "org/m1")
        );
        for refused in ["", "m1", "/m1", "local/", " /m1", "local/ "] {
            assert_eq!(parse_model_target(Some(refused)), None, "{refused:?}");
        }
        assert_eq!(parse_model_target(None), None);
    }

    #[test]
    fn the_projection_keeps_main_and_lite_and_the_provider_records() {
        let parsed = parse_legacy_cli_model_config(&json!({
            "provider": { "b": { "kind": "openai", "x": 1 }, "a": { "kind": "anthropic" } },
            "model": { "main": "b/m", "lite": "a/n" },
            "other": true,
        }))
        .expect("valid");
        let model = parsed.model.expect("model");
        assert_eq!(model.main, target("b", "m"));
        assert_eq!(model.lite, target("a", "n"));
        let providers = parsed.provider.expect("providers");
        let ids: Vec<&str> = providers.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
        assert_eq!(providers[0].1["x"], json!(1));
        let lite_only =
            parse_legacy_cli_model_config(&json!({ "model": { "lite": "a/n" } })).expect("valid");
        assert_eq!(lite_only.model.expect("model").main, None);
        assert_eq!(
            parse_legacy_cli_model_config(&json!({})).expect("valid"),
            LegacyCliModelConfigProjection::default()
        );
    }
}
