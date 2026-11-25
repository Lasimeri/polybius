//! Port of `packages/shared/src/model-selection.ts`: the user's model selection and its picker
//! value.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_schema::{Schema, object, string};

use super::errors::SharedError;

/// The user's complete choice for later model execution; it does not describe an Active Model
/// that already exists.
pub fn model_selection_schema() -> Schema {
    object([
        ("providerId", string().trim().min(1)),
        ("modelId", string().trim().min(1)),
        (
            "options",
            object([("reasoningLevel", string().trim().min(1).optional())])
                .strict()
                .optional(),
        ),
    ])
    .strict()
}

/// The `options` of a [`ModelSelection`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionOptions {
    /// The reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
}

/// The type inferred from [`model_selection_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelection {
    /// The provider id.
    pub provider_id: String,
    /// The model id.
    pub model_id: String,
    /// The selection options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<ModelSelectionOptions>,
}

/// Why a selection cannot be executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionIssue {
    /// `"selection-missing"`
    SelectionMissing,
    /// `"account-connection-unavailable"`
    AccountConnectionUnavailable,
    /// `"provider-not-found"`
    ProviderNotFound,
    /// `"model-not-found"`
    ModelNotFound,
    /// `"reasoning-level-missing"`
    ReasoningLevelMissing,
    /// `"reasoning-level-not-supported"`
    ReasoningLevelNotSupported,
}

/// The shared resolution result. Pages may show an incomplete selection; execution entry
/// points must also check `selection_issue`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveModelSelectionResult {
    /// The selection to use, `null` when none.
    pub effective_selection: Option<ModelSelection>,
    /// Why the selection cannot be executed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_issue: Option<SelectionIssue>,
}

/// The separator between model id and reasoning level in a picker value.
pub const ZCODE_MODEL_REASONING_SEPARATOR: &str = "$";

/// The display value of the UI picker and the legacy CLI; not a reversible serialization of
/// [`ModelSelection`].
pub fn format_model_picker_value(selection: Option<&ModelSelection>) -> String {
    // Only the display boundary shows an unbound selection as empty; execution still validates
    // the complete selection.
    let Some(selection) = selection else {
        return String::new();
    };
    let base = format!("{}/{}", selection.provider_id, selection.model_id);
    match selection
        .options
        .as_ref()
        .and_then(|options| options.reasoning_level.as_deref())
        .filter(|level| !level.is_empty())
    {
        Some(reasoning_level) => {
            format!("{base}{ZCODE_MODEL_REASONING_SEPARATOR}{reasoning_level}")
        }
        None => base,
    }
}

/// Parses only the picker and legacy string boundary; domain state and protocols must store a
/// [`ModelSelection`] directly.
pub fn parse_model_picker_value(value: &str) -> Result<ModelSelection, SharedError> {
    let normalized = value.trim_matches(is_js_whitespace);
    let provider_separator_index = match normalized.find('/') {
        Some(index) if index > 0 => index,
        _ => {
            return Err(SharedError::message(format!(
                "模型选择缺少 Provider: {normalized}"
            )));
        }
    };
    let provider_id = &normalized[..provider_separator_index];
    let raw_model_id = &normalized[provider_separator_index + 1..];
    let mut input = Map::new();
    input.insert(
        "providerId".to_owned(),
        Value::String(provider_id.to_owned()),
    );
    match raw_model_id.find(ZCODE_MODEL_REASONING_SEPARATOR) {
        Some(index) if index > 0 && index + 1 < raw_model_id.len() => {
            input.insert(
                "modelId".to_owned(),
                Value::String(raw_model_id[..index].to_owned()),
            );
            let mut options = Map::new();
            options.insert(
                "reasoningLevel".to_owned(),
                Value::String(raw_model_id[index + 1..].to_owned()),
            );
            input.insert("options".to_owned(), Value::Object(options));
        }
        _ => {
            input.insert("modelId".to_owned(), Value::String(raw_model_id.to_owned()));
        }
    }
    let parsed = model_selection_schema().parse(&Value::Object(input))?;
    Ok(zc_schema::typed::from_value(parsed)?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From test/modelSelection.test.ts.
    #[test]
    fn projects_provider_slash_model_and_reasoning_into_a_picker_value() {
        let selection = ModelSelection {
            provider_id: "openrouter".to_owned(),
            model_id: "vendor/model:free".to_owned(),
            options: Some(ModelSelectionOptions {
                reasoning_level: Some("high".to_owned()),
            }),
        };
        assert_eq!(
            parse_model_picker_value(&format_model_picker_value(Some(&selection)))
                .expect("round trip"),
            selection
        );
    }

    #[test]
    fn rejects_request_only_max_output_tokens() {
        assert!(
            !model_selection_schema()
                .safe_parse(&json!({
                    "providerId": "openrouter",
                    "modelId": "vendor/model:free",
                    "options": {"maxOutputTokens": 16_384, "reasoningLevel": "high"}
                }))
                .success
        );
    }

    #[test]
    fn rejects_values_without_an_explicit_provider() {
        let error = parse_model_picker_value("model-only").expect_err("no provider");
        assert!(error.to_string().contains("模型选择缺少 Provider"));
    }

    #[test]
    fn separator_at_either_end_stays_in_the_model_id() {
        let cases = [
            ("p/m$", "m$", None),
            ("p/$high", "$high", None),
            (" p/m$low ", "m", Some("low")),
        ];
        for (value, model_id, level) in cases {
            let selection = parse_model_picker_value(value).expect("valid");
            assert_eq!(selection.model_id, model_id);
            assert_eq!(
                selection
                    .options
                    .and_then(|options| options.reasoning_level)
                    .as_deref(),
                level
            );
        }
        assert_eq!(format_model_picker_value(None), "");
        assert!(parse_model_picker_value("p/ ").is_err());
    }

    #[test]
    fn selection_round_trips() {
        let value = json!({"providerId": "p", "modelId": "m", "options": {"reasoningLevel": "x"}});
        let parsed = model_selection_schema().parse(&value).expect("valid");
        let typed: ModelSelection = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }
}
